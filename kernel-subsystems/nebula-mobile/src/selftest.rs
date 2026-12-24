//! Boot-time self-test run on the live kernel. Powers the machine off when finished.
use crate::arch;
use crate::kernel::*;
use crate::process::spawn_elf;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use nebula_core::error::KernelError;
use nebula_core::frame::PAGE;
use nebula_core::fs::vfs;
use nebula_core::sched::{MAX_CPUS, State};
use nebula_core::sync::{Mutex, Relax, SpinLock};

static COUNT: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static LOW: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static STOP_LOW: AtomicBool = AtomicBool::new(false);
static SLEEP_DELTA: AtomicU64 = AtomicU64::new(u64::MAX);
static PASSES: AtomicU64 = AtomicU64::new(0);
static FAILS: AtomicU64 = AtomicU64::new(0);
static RO_PROBE: u64 = 0xdead_beef_cafe_f00d;
static mut XPROBE: [u32; 2] = [arch::RETURN_INSN, arch::RETURN_INSN];

unsafe extern "C" {
    fn u_hello();
    fn u_read_kernel();
    fn u_write_text();
    fn u_peek_peer();
    fn u_exec_stack();
    fn u_privileged();
    fn u_bad_ptr();
    fn u_spin();
}

extern "C" fn worker(i: usize) {
    while !STOP.load(Relaxed) {
        COUNT[i].fetch_add(1, Relaxed);
    }
}
extern "C" fn lowprio(_: usize) {
    while !STOP_LOW.load(Relaxed) {
        LOW.fetch_add(1, Relaxed);
    }
}
extern "C" fn sleeper(_: usize) {
    let t0 = ticks();
    sleep(10);
    SLEEP_DELTA.store(ticks() - t0, SeqCst);
}
extern "C" fn brief(_: usize) {}
#[inline(never)]
extern "C" fn text_probe() {}

fn ticks() -> u64 {
    arch::syscall(SYS_TICKS, 0)
}
fn sleep(n: u64) {
    arch::syscall(SYS_SLEEP, n);
}

fn check(name: &str, ok: bool) {
    if ok {
        PASSES.fetch_add(1, SeqCst);
        kprintln!("[ ok ] {name}");
    } else {
        FAILS.fetch_add(1, SeqCst);
        kprintln!("[FAIL] {name}");
    }
}

fn expect_fault(name: &str, kind: FaultKind, op: impl FnOnce()) {
    FAULT_SEEN.store(0, SeqCst);
    EXPECT_FAULT.store(true, SeqCst);
    op();
    EXPECT_FAULT.store(false, SeqCst);
    check(name, FAULT_SEEN.load(SeqCst) == kind as u64);
}

fn state(id: usize) -> State {
    locked(|| sched().threads[id].state)
}

/// Wait (bounded) for a thread to finish.
fn join(id: usize) -> bool {
    for _ in 0..500 {
        if state(id) == State::Dead {
            return true;
        }
        sleep(1);
    }
    false
}

fn run_user(name: &str, entry: unsafe extern "C" fn(), arg: u64, want: u64) {
    let ok = match spawn_user(entry as *const () as usize, arg as usize, 5) {
        Some(id) => join(id) && OUTCOME[id].load(SeqCst) == want,
        None => false,
    };
    check(name, ok);
}

fn memory_protection() {
    check("MMU and W^X controls are enabled", arch::protection_ok());
    expect_fault(
        "kernel write to .rodata faults",
        FaultKind::PermData,
        || {
            // SAFETY: deliberate permission fault, recovered by the trap handler.
            unsafe { core::ptr::write_volatile(&raw const RO_PROBE as usize as *mut u32, 0) }
        },
    );
    // SAFETY: reading a static.
    check(
        ".rodata unchanged",
        unsafe { core::ptr::read_volatile(&RO_PROBE) } == 0xdead_beef_cafe_f00d,
    );
    expect_fault("kernel write to .text faults", FaultKind::PermData, || {
        // SAFETY: deliberate permission fault, recovered by the trap handler.
        unsafe { core::ptr::write_volatile(text_probe as *const () as usize as *mut u32, 0) }
    });
    expect_fault(
        "kernel execute from .data faults",
        FaultKind::PermExec,
        || {
            // SAFETY: deliberate instruction abort; the handler returns to the caller.
            unsafe {
                let f: extern "C" fn() = core::mem::transmute(&raw const XPROBE as usize);
                f();
            }
        },
    );
}

fn physical_memory() {
    let free0 = with_frames(|f| f.free_frames());
    let p = with_frames(|f| f.alloc_contig(8)).unwrap_or(0);
    check("frame alloc_contig(8)", p != 0 && p % PAGE == 0);
    if p != 0 {
        // SAFETY: 8 pages just allocated, identity-mapped RW.
        let s = unsafe { core::slice::from_raw_parts_mut(p as usize as *mut u32, 8 * 1024) };
        for (i, w) in s.iter_mut().enumerate() {
            *w = i as u32 ^ 0x5a5a;
        }
        check(
            "frame memory read/write",
            s.iter().enumerate().all(|(i, w)| *w == i as u32 ^ 0x5a5a),
        );
    }
    check("frame free", with_frames(|f| f.free_contig(p, 8)).is_ok());
    check(
        "frame double free rejected",
        with_frames(|f| f.free_contig(p, 8)).is_err(),
    );
    check(
        "frame count restored",
        with_frames(|f| f.free_frames()) == free0,
    );
}

fn reserved_memory() {
    let Some(p) = platform() else { return };
    let (lo, hi) = ram();
    let inside = |r: &&nebula_core::fdt::Region| r.base >= lo && r.base + r.size <= hi;
    let held = p
        .reserved()
        .iter()
        .filter(inside)
        .all(|r| with_frames(|f| f.is_used(r.base) && f.is_used(r.base + r.size - 1)));
    check("allocator holds back every reserved region", held);
    // Not in the image's own block, which is mapped page by page.
    let block = arch::BLOCK;
    let probe = p.reserved().iter().filter(inside).find(|r| {
        // A screen inside a no-map region is deliberately mapped as device memory.
        let screen =
            p.fb.is_some_and(|f| r.base < f.base + f.size && f.base < r.base + r.size);
        r.no_map && !screen && r.base / block != arch::image_start() / block
    });
    match probe {
        Some(r) => expect_fault(
            "no-map reserved memory is not mapped",
            FaultKind::Unmapped,
            || {
                // SAFETY: deliberate translation fault, recovered by the trap handler.
                unsafe { core::ptr::read_volatile(r.base as usize as *const u32) };
            },
        ),
        None => kprintln!("[skip] no no-map region to probe"),
    }
}

fn scheduling() {
    let w = [
        spawn_kernel_on(worker, 0, 5, 1),
        spawn_kernel_on(worker, 1, 5, 1),
        spawn_kernel_on(worker, 2, 5, 1),
    ];
    let s = spawn_kernel_on(sleeper, 0, 7, 1);
    let low = spawn_kernel_on(lowprio, 0, 1, 1);
    let ([Some(a), Some(b), Some(c)], Some(s), Some(low)) = (w, s, low) else {
        check("spawn scheduler test threads", false);
        return;
    };
    let (c0, t0) = (arch::counter(), ticks());
    sleep(30);
    let (c1, t1) = (arch::counter(), ticks());
    let reload = tick_reload();
    check("sleep(30) wakes after 30 ticks", t1 - t0 == 30);
    check(
        "30 ticks span about 30 timer periods",
        c1 - c0 >= 29 * reload && c1 - c0 <= 33 * reload,
    );
    check(
        "3 non-yielding workers are all preempted in",
        COUNT.iter().all(|c| c.load(Relaxed) > 0),
    );
    let ran = locked(|| [a, b, c].map(|i| sched().threads[i].ran_ticks));
    check(
        "round-robin gives each worker >= 5 of 30 ticks",
        ran.iter().all(|&r| r >= 5),
    );
    check(
        "priority 1 thread starves while priority 5 runs",
        LOW.load(Relaxed) == 0,
    );
    check(
        "priority 7 sleeper wakes exactly on time",
        join(s) && SLEEP_DELTA.load(SeqCst) == 10,
    );
    STOP.store(true, SeqCst);
    check("workers return and exit", join(a) && join(b) && join(c));
    sleep(3);
    check(
        "low priority thread runs once higher ones are gone",
        LOW.load(Relaxed) > 0,
    );
    STOP_LOW.store(true, SeqCst);
    check("low priority thread exits", join(low));
}

fn reclamation() {
    let run = |n: usize| (0..n).all(|_| spawn_kernel(brief, 0, 5).is_some_and(join));
    let warm = run(10);
    let before = with_frames(|f| f.free_frames());
    let churn = run(100);
    let after = with_frames(|f| f.free_frames());
    check(
        "100 thread lifetimes leak no frames",
        warm && churn && before == after,
    );
}

static SHARED: SpinLock<(u64, u64)> = SpinLock::new((0, 0));
static SLEEPY: Mutex<(u64, u64), SleepRelax> = Mutex::new((0, 0));
static RAN_ON: AtomicU64 = AtomicU64::new(0);
static TURN: AtomicU64 = AtomicU64::new(0);
const ROUNDS: u64 = 2000;

struct SleepRelax;
impl Relax for SleepRelax {
    fn relax() {
        sleep(1);
    }
}

extern "C" fn contender(cpu: usize) {
    if arch::cpu_id() == cpu {
        RAN_ON.fetch_or(1 << cpu, SeqCst);
    }
    for _ in 0..ROUNDS {
        let d = arch::irq_save();
        {
            let mut g = SHARED.lock();
            // The two halves differ for a moment; only mutual exclusion hides that.
            let v = g.0;
            core::hint::black_box(&v);
            g.0 = v + 1;
            g.1 += 1;
        }
        arch::irq_restore(d);
    }
    for _ in 0..20 {
        let mut g = SLEEPY.lock();
        let v = g.0;
        arch::syscall(SYS_YIELD, 0);
        g.0 = v + 1;
        g.1 += 1;
    }
}

/// Two threads on different CPUs take strict turns.
extern "C" fn volley(side: usize) {
    for i in 0..200 {
        let mine = i * 2 + side as u64;
        while TURN.load(SeqCst) != mine {
            core::hint::spin_loop();
        }
        TURN.store(mine + 1, SeqCst);
    }
}

const INIT: &str = "/INIT.ELF";

fn run_program(arg: usize) -> Option<u64> {
    let id = spawn_elf(INIT, arg, 5).ok()?;
    join(id).then(|| OUTCOME[id].load(SeqCst))
}

fn programs() {
    if !crate::disk::present() {
        kprintln!("[skip] program loader checks: no disk");
        return;
    }
    if !cfg!(target_arch = "aarch64") {
        check(
            "loader reports unsupported on ARMv7",
            spawn_elf(INIT, 0, 5) == Err(KernelError::Unsupported),
        );
        return;
    }
    let fault = |k: FaultKind| Some(FAULTED | k as u64);
    check(
        "ELF64 program loads from disk and passes its syscall checks",
        run_program(0) == Some(EXITED),
    );
    check(
        "kernel reads back the file the program wrote",
        read_file("/OUT.TXT") == Ok(21),
    );
    let (a, b) = (spawn_elf(INIT, 1, 5), spawn_elf(INIT, 2, 5));
    check(
        "two programs at the same addresses stay isolated",
        match (a, b) {
            (Ok(a), Ok(b)) => {
                a != b
                    && join(a)
                    && join(b)
                    && OUTCOME[a].load(SeqCst) == EXITED
                    && OUTCOME[b].load(SeqCst) == EXITED
            }
            _ => false,
        },
    );
    check(
        "program writing kernel memory is killed",
        run_program(3) == fault(FaultKind::PermData),
    );
    check(
        "program writing its own code is killed",
        run_program(4) == fault(FaultKind::PermData),
    );
    check(
        "stack overflow hits the guard page",
        run_program(5) == fault(FaultKind::Unmapped),
    );
    check(
        "files left open by a dead program are released",
        run_program(6) == Some(EXITED)
            && crate::disk::with(|d| {
                let fd = d.open(0, "/LEFT.TXT", vfs::O_WRONLY)?;
                d.close(0, fd)
            })
            .is_ok(),
    );
    check(
        "loader rejects a file that is not ELF",
        spawn_elf("/MOTD.TXT", 0, 5) == Err(KernelError::BadFormat),
    );
    check(
        "loader reports a missing program",
        spawn_elf("/MISSING.ELF", 0, 5) == Err(KernelError::NotFound),
    );
    // Warm up every thread slot's kernel stack, then look for leaks.
    let warm = (0..3).all(|_| run_program(5).is_some());
    let before = with_frames(|f| f.free_frames());
    let churn = (0..20).all(|i| run_program(if i % 2 == 0 { 5 } else { 6 }).is_some());
    check(
        "20 program lifetimes leak no frames",
        warm && churn && with_frames(|f| f.free_frames()) == before,
    );
}

fn read_file(path: &str) -> Result<usize, KernelError> {
    let mut buf = [0; 64];
    crate::disk::with(|d| {
        let fd = d.open(0, path, vfs::O_RDONLY)?;
        let n = d.read(0, fd, &mut buf);
        d.close(0, fd)?;
        n
    })
}

fn multicore() {
    let n = crate::smp::online_count();
    if n < 2 {
        kprintln!("[skip] multi-core checks: one CPU online");
        return;
    }
    let ids: [Option<usize>; MAX_CPUS] = core::array::from_fn(|cpu| {
        (cpu < n)
            .then(|| spawn_kernel_on(contender, cpu, 5, 1 << cpu))
            .flatten()
    });
    let done = ids.iter().take(n).all(|id| id.is_some_and(join));
    check(
        "a pinned thread runs on each online CPU",
        done && RAN_ON.load(SeqCst) == (1 << n) - 1,
    );
    let want = (n as u64 * ROUNDS, n as u64 * ROUNDS);
    let d = arch::irq_save();
    let got = *SHARED.lock();
    arch::irq_restore(d);
    check("spinlock: no lost updates across CPUs", got == want);
    let got = *SLEEPY.lock();
    check(
        "mutex: no lost updates across CPUs",
        got == (n as u64 * 20, n as u64 * 20),
    );
    // Taking turns 400 times needs both cores at once: with one core each hand-over
    // would wait for the next 10 ms tick, about 400 ticks in total.
    let t0 = ticks();
    let a = spawn_kernel_on(volley, 0, 5, 1 << 1);
    let b = spawn_kernel_on(volley, 1, 5, 1 << (n - 1).min(2));
    let finished = a.is_some_and(join) && b.is_some_and(join);
    if n >= 3 {
        check(
            "two CPUs execute in parallel",
            finished && ticks() - t0 < 100,
        );
    }
}

fn user_mode() {
    let kernel_addr = &raw const RO_PROBE as u64;
    let peer = arch::user_stack(nebula_core::sched::MAX_THREADS - 1).0;
    let fault = |k: FaultKind| FAULTED | k as u64;
    run_user(
        "user process writes via syscall and exits 42",
        u_hello,
        0,
        EXITED | 42,
    );
    run_user(
        "user read of kernel memory kills the process",
        u_read_kernel,
        kernel_addr,
        fault(FaultKind::PermData),
    );
    run_user(
        "user write to own code kills the process",
        u_write_text,
        0,
        fault(FaultKind::PermData),
    );
    run_user(
        "user read of another stack kills the process",
        u_peek_peer,
        peer,
        fault(FaultKind::PermData),
    );
    run_user(
        "user execute from stack kills the process",
        u_exec_stack,
        0,
        fault(FaultKind::PermExec),
    );
    run_user(
        "user privileged instruction kills the process",
        u_privileged,
        0,
        fault(FaultKind::Other),
    );
    run_user(
        "write syscall rejects a kernel pointer",
        u_bad_ptr,
        kernel_addr,
        EXITED | 1,
    );
    let spin = u_spin as *const () as usize;
    let (x, y) = (spawn_user(spin, 0, 5), spawn_user(spin, 0, 5));
    check(
        "two user processes are preempted and both finish",
        match (x, y) {
            (Some(x), Some(y)) => {
                join(x)
                    && join(y)
                    && OUTCOME[x].load(SeqCst) == EXITED | 7
                    && OUTCOME[y].load(SeqCst) == EXITED | 7
            }
            _ => false,
        },
    );
    check(
        "spawn_user refuses a kernel entry point",
        spawn_user(text_probe as *const () as usize, 0, 5).is_none(),
    );
}

pub extern "C" fn supervisor(_: usize) {
    kprintln!("-- self-test --");
    memory_protection();
    physical_memory();
    reserved_memory();
    scheduling();
    reclamation();
    multicore();
    programs();
    user_mode();
    let before = ticks();
    for _ in 0..200 {
        arch::syscall(SYS_YIELD, 0);
    }
    check("200 yields return and time is monotonic", ticks() >= before);
    if psci_conduit() == nebula_core::fdt::PsciConduit::Absent {
        kprintln!("[skip] no PSCI firmware on this machine");
    } else {
        let v = arch::psci(psci_conduit(), 0x8400_0000, [0; 3]);
        check("PSCI_VERSION reports >= 1.0", v != u32::MAX && v >> 16 >= 1);
    }
    let (p, f) = (PASSES.load(SeqCst), FAILS.load(SeqCst));
    kprintln!("-- done: {p} passed, {f} failed --");
    kprintln!(
        "NEBULA-MOBILE SELFTEST: {}",
        if f == 0 { "PASS" } else { "FAIL" }
    );
    halt()
}
