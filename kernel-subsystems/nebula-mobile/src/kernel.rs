//! Architecture-independent kernel: boot, threads, processes, traps and syscalls.
use crate::arch::{self, FRAME_BYTES, Frame};
use crate::console;
use crate::gic::Gic;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use nebula_core::error::{KernelError, Result};
use nebula_core::fdt::{self, Platform, PsciConduit};
use nebula_core::frame::{FrameAlloc, PAGE};
use nebula_core::fs::vfs;
use nebula_core::layout::Layout;
use nebula_core::sched::{ANY_CPU, MAX_CPUS, MAX_THREADS, Scheduler, State};
use nebula_core::sync::RawSpinLock;
use nebula_core::uaccess;

pub const HZ: u64 = 100;
const STACK_FRAMES: usize = 4; // 16 KiB kernel stacks
const BITMAP_WORDS: usize = (arch::MAX_RAM / PAGE / 64) as usize;

pub const SYS_YIELD: u64 = 1;
pub const SYS_SLEEP: u64 = 2;
pub const SYS_EXIT: u64 = 3;
pub const SYS_TICKS: u64 = 4;
pub const SYS_WRITE: u64 = 5;
pub const SYS_OPEN: u64 = 6;
pub const SYS_READ: u64 = 7;
pub const SYS_CLOSE: u64 = 8;
pub const SYS_READDIR: u64 = 9;
/// Bytes moved through the kernel stack at a time.
const CHUNK: usize = 512;

/// Outcome of a user process: flag in the high word, exit code or fault kind in the low.
pub const EXITED: u64 = 1 << 32;
pub const FAULTED: u64 = 2 << 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    PermData = 1,
    PermExec = 2,
    Other = 3,
    /// Nothing is mapped there.
    Unmapped = 4,
}
pub enum Event {
    Irq,
    Syscall,
    Fault(FaultKind),
}

static mut SCHED: Scheduler = Scheduler::new();
static mut FRAMES: Option<FrameAlloc<'static>> = None;
static mut BITMAP: [u64; BITMAP_WORDS] = [0; BITMAP_WORDS];
static mut KSTACKS: [u64; MAX_THREADS] = [0; MAX_THREADS];
static mut IS_USER: [bool; MAX_THREADS] = [false; MAX_THREADS];
static ACTIVE_SPACE: [AtomicUsize; MAX_CPUS] = [const { AtomicUsize::new(0) }; MAX_CPUS];
static mut GIC: Option<Gic> = None;
static mut PLATFORM: Option<Platform> = None;
static mut RAM: (u64, u64) = (0, 0);
static mut TIMER_IRQ: u32 = 0;
static mut PSCI: PsciConduit = PsciConduit::Absent;
static mut TICK_RELOAD: u64 = 0;
pub static EXPECT_FAULT: AtomicBool = AtomicBool::new(false);
pub static FAULT_SEEN: AtomicU64 = AtomicU64::new(0);
pub static OUTCOME: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(0) }; MAX_THREADS];

/// Exclusive-access instructions need the MMU on, so there is no locking before that.
static MMU_ON: AtomicBool = AtomicBool::new(false);
const NOBODY: usize = usize::MAX;

/// A spinlock that knows its holder, so the holder can take it again.
struct OwnedLock {
    raw: RawSpinLock,
    owner: AtomicUsize,
}

impl OwnedLock {
    const fn new() -> Self {
        OwnedLock {
            raw: RawSpinLock::new(),
            owner: AtomicUsize::new(NOBODY),
        }
    }
    fn held_here(&self) -> bool {
        self.owner.load(SeqCst) == arch::cpu_id()
    }
    /// Returns whether this call took the lock and so must release it.
    fn acquire(&self) -> bool {
        if !MMU_ON.load(SeqCst) || self.held_here() {
            return false;
        }
        self.raw.lock();
        self.owner.store(arch::cpu_id(), SeqCst);
        true
    }
    fn release(&self) {
        self.owner.store(NOBODY, SeqCst);
        self.raw.unlock();
    }
}

/// The big kernel lock: scheduler, allocator, filesystem and processes. Held for the whole
/// of every trap, until the CPU has left the outgoing thread's stack.
static KERNEL: OwnedLock = OwnedLock::new();
static CONSOLE: OwnedLock = OwnedLock::new();

/// Called from the trap return path. Not for use elsewhere.
pub fn unlock_kernel() {
    if KERNEL.held_here() {
        KERNEL.release();
    }
}

/// Run `f` with the console to itself.
fn with_console<R>(f: impl FnOnce() -> R) -> R {
    let d = arch::irq_save();
    let taken = CONSOLE.acquire();
    let r = f();
    if taken {
        CONSOLE.release();
    }
    arch::irq_restore(d);
    r
}

pub fn print(args: core::fmt::Arguments) {
    use core::fmt::Write;
    with_console(|| {
        let _ = console::Writer.write_fmt(args);
    });
}

/// Run `f` with IRQs masked and the kernel lock held.
pub fn locked<R>(f: impl FnOnce() -> R) -> R {
    let d = arch::irq_save();
    let taken = KERNEL.acquire();
    let r = f();
    if taken {
        KERNEL.release();
    }
    arch::irq_restore(d);
    r
}

pub fn sched() -> &'static mut Scheduler {
    // SAFETY: callers are trap handlers or hold `locked`; both hold the kernel lock.
    unsafe { &mut *(&raw mut SCHED) }
}

fn frames() -> &'static mut FrameAlloc<'static> {
    // SAFETY: as for `sched`; FRAMES is set during boot before any use.
    let frames = unsafe { (*(&raw mut FRAMES)).as_mut() };
    match frames {
        Some(f) => f,
        None => fatal("frame allocator used before boot set it up"),
    }
}

pub fn with_frames<R>(f: impl FnOnce(&mut FrameAlloc<'static>) -> R) -> R {
    locked(|| f(frames()))
}

pub fn free_frame(pa: u64) {
    if with_frames(|f| f.free_contig(pa, 1)).is_err() {
        fatal("process page bookkeeping is corrupt");
    }
}

pub fn psci_conduit() -> PsciConduit {
    // SAFETY: written once during single-threaded boot.
    unsafe { PSCI }
}

pub fn tick_reload() -> u64 {
    // SAFETY: written once during single-threaded boot.
    unsafe { TICK_RELOAD }
}

/// The interrupt controller and timer interrupt, for cores starting up.
#[cfg(target_arch = "aarch64")]
pub fn interrupt_controller() -> Option<(Gic, u32)> {
    // SAFETY: written once during single-threaded boot, before any core is started.
    unsafe { (*(&raw const GIC)).map(|g| (g, TIMER_IRQ)) }
}

/// The managed RAM range.
pub fn ram() -> (u64, u64) {
    // SAFETY: written once during single-threaded boot.
    unsafe { RAM }
}

pub fn platform() -> Option<&'static Platform> {
    // SAFETY: written once during single-threaded boot.
    unsafe { (*(&raw const PLATFORM)).as_ref() }
}

/// Stop. A machine with a screen is left on so the log can be read; otherwise it is
/// powered off if the firmware can do that.
pub fn halt() -> ! {
    if !console::has_screen() {
        let _ = arch::psci(psci_conduit(), 0x8400_0008, [0; 3]); // SYSTEM_OFF
    }
    arch::park()
}

fn fatal(why: &str) -> ! {
    kprintln!("NEBULA FATAL: {why}");
    halt()
}

// ---- boot ---------------------------------------------------------------------------
/// Read the device tree the bootloader passed. Until it has been read there is no
/// console, so a bad pointer or tree can only stop the CPU.
fn read_device_tree(ptr: usize) -> Platform {
    if ptr == 0 || !ptr.is_multiple_of(4) {
        arch::park();
    }
    // SAFETY: the boot protocol says ptr addresses a DTB in RAM.
    let total = u32::from_be(unsafe { core::ptr::read_volatile((ptr + 4) as *const u32) });
    if !(40..=2 << 20).contains(&total) {
        arch::park();
    }
    // SAFETY: size bounded above; the tree is not modified while it is borrowed.
    let blob = unsafe { core::slice::from_raw_parts(ptr as *const u8, total as usize) };
    match fdt::parse(blob) {
        Ok(p) => p,
        Err(_) => arch::park(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn kmain(dtb_ptr: usize) -> ! {
    let parsed = read_device_tree(dtb_ptr);
    // SAFETY: single-threaded boot; the static is never written again.
    let info: &'static Platform = unsafe {
        PSCI = parsed.psci;
        *(&raw mut PLATFORM) = Some(parsed);
        match (*(&raw const PLATFORM)).as_ref() {
            Some(p) => p,
            None => arch::park(),
        }
    };
    console::init(info, arch::ADDR_LIMIT);
    kprintln!(
        "Nebula Mobile {} ({}) - privilege level {}",
        env!("CARGO_PKG_VERSION"),
        arch::NAME,
        arch::privilege()
    );
    kprintln!(
        "dtb: {:#x} ({} bytes)  cpus: {}  psci: {:?}",
        dtb_ptr,
        info.total_size,
        info.cpus,
        info.psci
    );
    for b in info.banks() {
        kprintln!("ram bank: {:#x}+{} MiB", b.base, b.size >> 20);
    }
    kprintln!("reserved regions: {}", info.reserved().len());
    kprintln!("uart: {:x?}", info.uart);
    if let Some(f) = info.fb {
        kprintln!(
            "screen: {}x{} {:?} at {:#x}",
            f.width,
            f.height,
            f.format,
            f.base
        );
    }

    let image = (arch::image_start(), arch::image_end());
    let layout = match Layout::new(info, image, arch::BLOCK, arch::ADDR_LIMIT) {
        Ok(l) => l,
        Err(e) => {
            kprintln!("image {:#x}..{:#x}: {e:?}", image.0, image.1);
            fatal("cannot plan memory");
        }
    };
    if let Err(e) = arch::mmu_enable(&layout) {
        fatal(e);
    }
    MMU_ON.store(true, SeqCst);
    // SAFETY: single-threaded boot.
    unsafe { RAM = (layout.ram_start, layout.ram_end) };
    kprintln!(
        "mmu: on; managed ram {:#x}..{:#x}; image {:#x}..{:#x}",
        layout.ram_start,
        layout.ram_end,
        image.0,
        image.1
    );

    let base = (image.1 + PAGE - 1) & !(PAGE - 1);
    let count = (layout.ram_end.saturating_sub(base) / PAGE) as usize;
    // SAFETY: single-threaded boot; BITMAP is used only through FRAMES afterwards.
    unsafe {
        let bits: &'static mut [u64] = &mut *(&raw mut BITMAP);
        let Ok(mut fa) = FrameAlloc::new(bits, base, count) else {
            fatal("frame bitmap")
        };
        layout.for_each_unusable(|addr, len| fa.reserve(addr, len));
        *(&raw mut FRAMES) = Some(fa);
    }
    let free = with_frames(|f| f.free_frames());
    kprintln!("frames: {} free ({} MiB)", free, (free as u64 * PAGE) >> 20);

    let gic = match Gic::init(info.gic, info.timer_irq) {
        Ok(g) => g,
        Err(e) => fatal(e),
    };
    let freq = match info.timer_hz {
        0 => arch::timer_freq(),
        hz => hz as u64,
    };
    if freq < HZ {
        fatal("timer frequency unknown");
    }
    // SAFETY: single-threaded boot.
    unsafe {
        *(&raw mut GIC) = Some(gic);
        TIMER_IRQ = info.timer_irq;
        TICK_RELOAD = freq / HZ;
    }
    kprintln!(
        "timer: {} Hz counter, {} Hz tick, irq {}",
        freq,
        HZ,
        info.timer_irq
    );
    kprintln!("gic: {:x?}", info.gic);

    crate::disk::init(info);
    let online = crate::smp::start_secondaries(info);
    kprintln!("smp: {online} cpu(s) online");

    // The self-test's supervisor stays on the boot core.
    if spawn_kernel_on(crate::selftest::supervisor, 0, 9, 1).is_none() {
        fatal("cannot start the first thread");
    }
    arch::timer_arm(tick_reload());
    arch::enable_irqs();
    loop {
        arch::wfi(); // thread 0 is the idle thread
    }
}

// ---- threads and processes ----------------------------------------------------------
extern "C" fn thread_exit() -> ! {
    loop {
        arch::syscall(SYS_EXIT, 0);
    }
}

pub fn spawn_kernel(entry: extern "C" fn(usize), arg: usize, prio: u8) -> Option<usize> {
    spawn_kernel_on(entry, arg, prio, ANY_CPU)
}

/// Spawn a kernel thread restricted to the CPUs in `affinity`.
pub fn spawn_kernel_on(
    entry: extern "C" fn(usize),
    arg: usize,
    prio: u8,
    affinity: u8,
) -> Option<usize> {
    spawn(
        entry as *const () as usize,
        arg,
        prio,
        affinity,
        Mode::Kernel,
    )
}

/// Start an EL0/PL0 process. `entry` must lie inside the user text section.
pub fn spawn_user(entry: usize, arg: usize, prio: u8) -> Option<usize> {
    let (lo, hi) = arch::user_text();
    if (entry as u64) < lo || entry as u64 >= hi {
        return None;
    }
    spawn(entry, arg, prio, ANY_CPU, Mode::User)
}

/// A thread for a loaded program; its address space is filled in by the caller before the
/// kernel lock is released.
pub fn spawn_process(entry: u64, arg: usize, prio: u8, stack_top: u64) -> Option<usize> {
    let mode = Mode::Program { stack_top };
    spawn(entry as usize, arg, prio, ANY_CPU, mode)
}

/// Discard a thread that was spawned but, with the lock still held, has never run.
pub fn abandon(id: usize) {
    sched().threads[id].state = State::Dead;
}

#[derive(Clone, Copy)]
enum Mode {
    Kernel,
    /// Built-in test code in the image's user text, with a one-page stack.
    User,
    /// A program loaded from disk into its own window.
    Program {
        stack_top: u64,
    },
}

fn spawn(entry: usize, arg: usize, prio: u8, affinity: u8, mode: Mode) -> Option<usize> {
    locked(|| {
        let stack = frames().alloc_contig(STACK_FRAMES)?;
        let Some(id) = sched().spawn_on(0, prio, affinity) else {
            let _ = frames().free_contig(stack, STACK_FRAMES);
            return None;
        };
        // SAFETY: IRQs are masked. A reused slot's old thread is Dead and no longer on its
        // stack, and the new stack is fresh identity-mapped memory.
        unsafe {
            let old = KSTACKS[id];
            if old != 0 && frames().free_contig(old, STACK_FRAMES).is_err() {
                fatal("kernel stack bookkeeping is corrupt");
            }
            KSTACKS[id] = stack;
            IS_USER[id] = !matches!(mode, Mode::Kernel);
            OUTCOME[id].store(0, SeqCst);
            let len = STACK_FRAMES * PAGE as usize;
            core::ptr::write_bytes(stack as usize as *mut u8, 0, len);
            let fp = stack as usize + len - FRAME_BYTES;
            let user_sp = match mode {
                Mode::Kernel => None,
                Mode::User => {
                    let (lo, hi) = arch::user_stack(id);
                    // Never hand a new process what the previous one left behind.
                    core::ptr::write_bytes(lo as usize as *mut u8, 0, (hi - lo) as usize);
                    Some(hi)
                }
                Mode::Program { stack_top } => Some(stack_top),
            };
            (*(fp as *mut Frame)).init(entry, arg, thread_exit as *const () as usize, user_sp);
            sched().threads[id].sp = fp;
        }
        Some(id)
    })
}

/// Release what a finished thread owned: open files and program pages.
fn retire(id: usize) {
    // Failing to flush a dead process's writes must not stop the kernel.
    if let Err(e) = crate::disk::with(|d| d.close_all(id))
        && e != KernelError::NotFound
    {
        kprintln!("disk: flush after exit failed: {e:?}");
    }
    crate::process::release(id);
}

// ---- traps ---------------------------------------------------------------------------
/// Save the outgoing context, pick the next thread and install its address space.
fn reschedule(f: *mut Frame) -> *mut Frame {
    let s = sched();
    let cpu = arch::cpu_id();
    let sp = s.switch(cpu, f as usize);
    let next = s.current(cpu);
    // SAFETY: the kernel lock is held.
    let space = if unsafe { IS_USER[next] } { next } else { 0 };
    if ACTIVE_SPACE[cpu].swap(space, SeqCst) != space {
        arch::activate(space);
    }
    sp as *mut Frame
}

pub fn on_trap(f: *mut Frame, ev: Event, from_user: bool) -> *mut Frame {
    let cpu = arch::cpu_id();
    if KERNEL.held_here() {
        // A trap inside the kernel's own critical section cannot be recovered from.
        kprintln!("NEBULA FATAL: exception while holding the kernel lock");
        // SAFETY: f is the frame just pushed.
        unsafe { (*f).describe() };
        halt()
    }
    KERNEL.acquire(); // released by `trap_exit`
    // SAFETY: f is the frame the vector stub just pushed on the current kernel stack.
    let fr = unsafe { &mut *f };
    match ev {
        Event::Irq => {
            // SAFETY: GIC is initialised before IRQs are unmasked.
            let Some(gic) = (unsafe { (*(&raw const GIC)).as_ref() }) else {
                fatal("irq before gic")
            };
            let id = gic.ack();
            if id >= 1020 {
                return f; // spurious
            }
            // SAFETY: written once during boot.
            if id == unsafe { TIMER_IRQ } {
                arch::timer_arm(tick_reload());
                gic.eoi(id);
                sched().tick(cpu);
                return reschedule(f);
            }
            gic.eoi(id);
            f
        }
        Event::Syscall => syscall(f, fr, from_user),
        Event::Fault(kind) => {
            if from_user {
                // A faulting process is terminated; the kernel carries on.
                let id = sched().current(cpu);
                OUTCOME[id].store(FAULTED | kind as u64, SeqCst);
                sched().exit_current(cpu);
                retire(id);
                return reschedule(f);
            }
            if kind != FaultKind::Other && EXPECT_FAULT.swap(false, SeqCst) {
                FAULT_SEEN.store(kind as u64, SeqCst);
                match kind {
                    FaultKind::PermExec => fr.return_to_caller(),
                    _ => fr.skip_instruction(),
                }
                return f;
            }
            kprintln!("NEBULA FATAL: unexpected kernel exception");
            fr.describe();
            halt()
        }
    }
}

fn syscall(f: *mut Frame, fr: &mut Frame, from_user: bool) -> *mut Frame {
    let (n, args) = fr.syscall_args();
    let s = sched();
    let cpu = arch::cpu_id();
    let me = s.current(cpu);
    match n {
        SYS_YIELD => reschedule(f),
        SYS_SLEEP => {
            s.sleep_current(cpu, args[0]);
            reschedule(f)
        }
        SYS_EXIT => {
            if from_user {
                OUTCOME[me].store(EXITED | (args[0] & 0xffff_ffff), SeqCst);
            }
            s.exit_current(cpu);
            retire(me);
            reschedule(f)
        }
        SYS_TICKS => {
            fr.set_ret(s.now);
            f
        }
        _ => {
            let result = if from_user {
                file_call(me, n, args)
            } else {
                Err(KernelError::PermissionDenied)
            };
            fr.set_ret(result.unwrap_or_else(KernelError::syscall_return));
            f
        }
    }
}

// ---- user memory ----------------------------------------------------------------------
/// Whether thread `me` may access `len` bytes at `ptr`, writing if `write`.
fn user_may(me: usize, ptr: u64, len: u64, write: bool) -> bool {
    if ptr >= arch::USER_BASE {
        return uaccess::pages_ok(ptr, len, |page| {
            arch::user_lookup(me, page).is_some_and(|(_, writable)| writable || !write)
        });
    }
    // The built-in test programs: their code (read only) and their one stack page.
    let stack = arch::user_stack(me);
    if write {
        uaccess::range_ok(ptr, len, &[stack])
    } else {
        uaccess::range_ok(ptr, len, &[arch::user_text(), stack])
    }
}

fn copy_in(ptr: u64, into: &mut [u8]) {
    for (i, b) in into.iter_mut().enumerate() {
        // SAFETY: the caller validated the range against the active address space.
        *b = unsafe { core::ptr::read_volatile((ptr as usize + i) as *const u8) };
    }
}

fn copy_out(ptr: u64, from: &[u8]) {
    for (i, &b) in from.iter().enumerate() {
        // SAFETY: the caller validated the range as writable by this process.
        unsafe { core::ptr::write_volatile((ptr as usize + i) as *mut u8, b) };
    }
}

fn write_console(bytes: &[u8]) {
    with_console(|| {
        for &b in bytes {
            console::put(if b == b'\n' || (0x20..0x7f).contains(&b) {
                b
            } else {
                b'?'
            });
        }
    });
}

/// The descriptor-based syscalls. Descriptor 0 is an empty input; 1 and 2 are the console.
fn file_call(me: usize, n: u64, [a, b, c]: [u64; 3]) -> Result<u64> {
    let fd = usize::try_from(a).map_err(|_| KernelError::BadDescriptor)?;
    let mut buf = [0u8; CHUNK];
    match n {
        SYS_OPEN => {
            // open(path, length, flags)
            let (ptr, len) = (a, b);
            let path = buf
                .get_mut(..len as usize)
                .filter(|p| p.len() <= vfs::MAX_PATH)
                .ok_or(KernelError::InvalidArgument)?;
            if !user_may(me, ptr, len, false) {
                return Err(KernelError::BadAddress);
            }
            copy_in(ptr, path);
            let path = core::str::from_utf8(path).map_err(|_| KernelError::InvalidArgument)?;
            let flags = u32::try_from(c).map_err(|_| KernelError::InvalidArgument)?;
            crate::disk::with(|d| d.open(me, path, flags)).map(|fd| fd as u64)
        }
        SYS_CLOSE => crate::disk::with(|d| d.close(me, fd)).map(|()| 0),
        SYS_READ | SYS_WRITE | SYS_READDIR => {
            let ptr = b;
            // Longer transfers are shortened, as POSIX allows.
            let len = c.min(uaccess::MAX_IO);
            if len == 0 {
                return Ok(0);
            }
            // Refuse before consuming an entry that might not fit.
            if n == SYS_READDIR && len < vfs::MAX_NAME as u64 {
                return Err(KernelError::InvalidArgument);
            }
            if !user_may(me, ptr, len, n != SYS_WRITE) {
                return Err(KernelError::BadAddress);
            }
            match (n, fd) {
                (SYS_READ, 0) => Ok(0),
                (SYS_WRITE, 1 | 2) => {
                    let mut done = 0;
                    while done < len {
                        let part = &mut buf[..(len - done).min(CHUNK as u64) as usize];
                        copy_in(ptr + done, part);
                        write_console(part);
                        done += part.len() as u64;
                    }
                    Ok(done)
                }
                (_, 0..vfs::FIRST_FD) => Err(KernelError::BadDescriptor),
                (SYS_READDIR, _) => match crate::disk::with(|d| d.read_dir(me, fd))? {
                    None => Ok(0),
                    Some(e) => {
                        copy_out(ptr, e.name());
                        Ok(e.name().len() as u64)
                    }
                },
                _ => {
                    let mut done = 0;
                    while done < len {
                        let part = &mut buf[..(len - done).min(CHUNK as u64) as usize];
                        let moved = if n == SYS_READ {
                            let got = crate::disk::with(|d| d.read(me, fd, part));
                            if let Ok(got) = got {
                                copy_out(ptr + done, &part[..got]);
                            }
                            got
                        } else {
                            copy_in(ptr + done, part);
                            crate::disk::with(|d| d.write(me, fd, part))
                        };
                        match moved {
                            Ok(m) => {
                                done += m as u64;
                                if m < part.len() {
                                    break;
                                }
                            }
                            // Report what already moved; the error recurs on the next call.
                            Err(_) if done > 0 => break,
                            Err(e) => return Err(e),
                        }
                    }
                    Ok(done)
                }
            }
        }
        _ => Err(KernelError::Unsupported),
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    kprintln!("NEBULA PANIC: {info}");
    halt()
}
