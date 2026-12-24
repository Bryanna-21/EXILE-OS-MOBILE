//! ARMv7-A layer: trap frame, short-descriptor MMU with one address space per thread
//! slot, generic timer, PSCI.
use crate::kernel::{Event, FaultKind};
use core::arch::{asm, global_asm};
use nebula_core::error::{KernelError, Result as KernelResult};
use nebula_core::fdt::PsciConduit;
use nebula_core::layout::{Layout, Mapping};
use nebula_core::pt::Kind;
use nebula_core::pt32;
use nebula_core::sched::MAX_THREADS;

global_asm!(include_str!("a32_boot.S"), options(raw));
global_asm!(include_str!("a32_user.S"), options(raw));

pub const NAME: &str = "ARMv7-A";
pub const FRAME_BYTES: usize = 72;
pub const MAX_RAM: u64 = 1 << 30;
/// Encoding of `bx lr`, used by the execute-from-data probe.
pub const RETURN_INSN: u32 = 0xe12f_ff1e;
const PAGE: u64 = 4096;
const MIB: u64 = 1 << 20;
pub const BLOCK: u64 = MIB;
pub const ADDR_LIMIT: u64 = 1 << 32;

#[repr(C)]
pub struct Frame {
    sp_usr: u32,
    lr_usr: u32,
    r: [u32; 13],
    lr_svc: u32,
    pc: u32,
    cpsr: u32,
}

impl Frame {
    /// Build the initial context. `user_sp` selects PL0 (USR mode); otherwise SVC.
    pub fn init(&mut self, entry: usize, arg: usize, exit: usize, user_sp: Option<u64>) {
        self.r[0] = arg as u32;
        self.pc = entry as u32;
        match user_sp {
            Some(sp) => {
                self.sp_usr = sp as u32;
                self.cpsr = 0x10; // USR, interrupts enabled
            }
            None => {
                self.lr_svc = exit as u32;
                self.cpsr = 0x13; // SVC, interrupts enabled
            }
        }
    }
    pub fn syscall_args(&self) -> (u64, [u64; 3]) {
        let a = [self.r[0], self.r[1], self.r[2]].map(u64::from);
        (self.r[7] as u64, a)
    }
    pub fn set_ret(&mut self, v: u64) {
        self.r[0] = v as u32;
        self.r[1] = (v >> 32) as u32;
    }
    pub fn skip_instruction(&mut self) {
        self.pc += 4;
    }
    pub fn return_to_caller(&mut self) {
        self.pc = self.lr_svc;
    }
    pub fn describe(&self) {
        let (dfsr, dfar, ifsr): (u32, u32, u32);
        // SAFETY: read-only fault registers.
        unsafe {
            asm!("mrc p15, 0, {0}, c5, c0, 0", "mrc p15, 0, {1}, c6, c0, 0",
                 "mrc p15, 0, {2}, c5, c0, 1", out(reg) dfsr, out(reg) dfar, out(reg) ifsr,
                 options(nomem, nostack));
        }
        kprintln!(
            "  PC={:#x} CPSR={:#x} DFSR={:#x} DFAR={:#x} IFSR={:#x}",
            self.pc,
            self.cpsr,
            dfsr,
            dfar,
            ifsr
        );
    }
}

fn status(fsr: u32) -> u32 {
    (fsr & 0xf) | ((fsr >> 6) & 0x10)
}
fn is_permission(fsr: u32) -> bool {
    matches!(status(fsr), 13 | 15)
}

#[unsafe(no_mangle)]
pub extern "C" fn trap_entry(f: *mut Frame, kind: usize) -> *mut Frame {
    let fsr: u32;
    let ev = match kind {
        6 => Event::Irq,
        2 => Event::Syscall,
        4 => {
            // SAFETY: read DFSR inside the data-abort path, before anything can fault.
            unsafe { asm!("mrc p15, 0, {0}, c5, c0, 0", out(reg) fsr, options(nomem, nostack)) };
            Event::Fault(if is_permission(fsr) {
                FaultKind::PermData
            } else if matches!(status(fsr), 5 | 7) {
                FaultKind::Unmapped
            } else {
                FaultKind::Other
            })
        }
        3 => {
            // SAFETY: read IFSR inside the prefetch-abort path.
            unsafe { asm!("mrc p15, 0, {0}, c5, c0, 1", out(reg) fsr, options(nomem, nostack)) };
            Event::Fault(if is_permission(fsr) {
                FaultKind::PermExec
            } else {
                FaultKind::Other
            })
        }
        _ => Event::Fault(FaultKind::Other),
    };
    // SAFETY: f is the frame the vector stub just pushed.
    let from_user = unsafe { (*f).cpsr } & 0x1f == 0x10;
    crate::kernel::on_trap(f, ev, from_user)
}

/// Runs on the incoming thread's stack after every trap.
#[unsafe(no_mangle)]
pub extern "C" fn trap_exit() {
    crate::kernel::unlock_kernel();
}

// Multi-core bring-up is AArch64 only; an ARMv7 phone runs on its boot core.
pub fn cpu_id() -> usize {
    0
}
pub fn mpidr() -> u64 {
    0
}
pub fn start_cpu(_c: PsciConduit, _cpu: usize, _hardware_id: u64) -> KernelResult<()> {
    Err(KernelError::Unsupported)
}

pub fn privilege() -> u64 {
    let v: u32;
    // SAFETY: read CPSR.
    unsafe { asm!("mrs {0}, cpsr", out(reg) v, options(nomem, nostack)) };
    if v & 0x1f == 0x13 { 1 } else { 0 }
}

pub fn protection_ok() -> bool {
    let v: u32;
    // SAFETY: read SCTLR.
    unsafe { asm!("mrc p15, 0, {0}, c1, c0, 0", out(reg) v, options(nomem, nostack)) };
    let want = 1 | 1 << 2 | 1 << 12 | 1 << 19; // M C I WXN
    v & want == want
}

pub fn timer_freq() -> u64 {
    let v: u32;
    // SAFETY: read CNTFRQ.
    unsafe { asm!("mrc p15, 0, {0}, c14, c0, 0", out(reg) v, options(nomem, nostack)) };
    v as u64
}

pub fn counter() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: read CNTPCT.
    unsafe {
        asm!("isb", "mrrc p15, 0, {0}, {1}, c14", out(reg) lo, out(reg) hi, options(nomem, nostack))
    };
    (hi as u64) << 32 | lo as u64
}

pub fn timer_arm(reload: u64) {
    // SAFETY: CNTP_TVAL then CNTP_CTL.ENABLE.
    unsafe {
        asm!("mcr p15, 0, {0}, c14, c2, 0", "mcr p15, 0, {1}, c14, c2, 1", "isb",
             in(reg) reload as u32, in(reg) 1u32, options(nomem, nostack));
    }
}

pub fn irq_save() -> usize {
    let d: usize;
    // SAFETY: masks IRQs; restored by irq_restore.
    unsafe { asm!("mrs {0}, cpsr", "cpsid i", out(reg) d, options(nostack)) };
    d
}

pub fn irq_restore(d: usize) {
    if d & 0x80 == 0 {
        // SAFETY: IRQs were enabled when irq_save ran.
        unsafe { asm!("cpsie i", options(nostack)) };
    }
}

pub fn enable_irqs() {
    // SAFETY: caller has finished the setup the handlers rely on.
    unsafe { asm!("cpsie i", options(nostack)) };
}

pub fn wfi() {
    // SAFETY: idle instruction.
    unsafe { asm!("wfi", options(nomem, nostack)) };
}

pub fn syscall(n: u64, a: u64) -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: SVC re-enters through the vector table. SVC from SVC mode overwrites
    // lr_svc, so lr is declared clobbered.
    unsafe {
        asm!("svc #0", in("r7") n as u32, inlateout("r0") a as u32 => lo, out("r1") hi,
             out("lr") _, options(nostack));
    }
    (hi as u64) << 32 | lo as u64
}

pub fn psci(c: PsciConduit, fid: u32, args: [u64; 3]) -> u32 {
    let mut r = fid;
    let [a, b, d] = args.map(|v| v as u32);
    // SAFETY: SMCCC call; r0-r3, r12 and lr are declared clobbered (no VFP on this target).
    unsafe {
        match c {
            PsciConduit::Hvc => {
                asm!(".arch_extension virt", "hvc #0", inout("r0") r, inlateout("r1") a => _,
                                     inlateout("r2") b => _, inlateout("r3") d => _, out("r12") _,
                                     out("lr") _, options(nostack))
            }
            PsciConduit::Smc => {
                asm!(".arch_extension sec", "smc #0", inout("r0") r, inlateout("r1") a => _,
                                     inlateout("r2") b => _, inlateout("r3") d => _, out("r12") _,
                                     out("lr") _, options(nostack))
            }
            PsciConduit::Absent => return u32::MAX,
        }
    }
    r
}

pub fn park() -> ! {
    loop {
        // SAFETY: park with interrupts masked.
        unsafe { asm!("cpsid aif", "wfi", options(nomem, nostack)) };
    }
}

// ---- MMU -----------------------------------------------------------------------------
#[repr(C, align(16384))]
#[derive(Clone, Copy)]
struct L1([u32; 4096]);
#[repr(C, align(1024))]
#[derive(Clone, Copy)]
struct L2([u32; 256]);
static mut L1S: [L1; MAX_THREADS] = [L1([0; 4096]); MAX_THREADS];
static mut L2S: [L2; MAX_THREADS] = [L2([0; 256]); MAX_THREADS];

#[repr(C, align(4096))]
struct UserStacks([[u8; 4096]; MAX_THREADS]);
static mut USTACKS: UserStacks = UserStacks([[0; 4096]; MAX_THREADS]);

unsafe extern "C" {
    static __text_start: u8;
    static __text_end: u8;
    static __rodata_start: u8;
    static __rodata_end: u8;
    static __user_start: u8;
    static __user_end: u8;
    static __kernel_start: u8;
    static __kernel_end: u8;
}

fn sym(p: *const u8) -> u64 {
    p as usize as u64
}
pub fn image_start() -> u64 {
    sym(&raw const __kernel_start)
}
pub fn image_end() -> u64 {
    sym(&raw const __kernel_end)
}
pub fn user_text() -> (u64, u64) {
    (sym(&raw const __user_start), sym(&raw const __user_end))
}
pub fn user_stack(slot: usize) -> (u64, u64) {
    let base = (&raw const USTACKS) as usize as u64 + slot as u64 * PAGE;
    (base, base + PAGE)
}

/// TTBR0 value: inner/outer write-back write-allocate, shareable table walks.
fn ttbr(n: usize) -> u32 {
    // SAFETY: only takes the address of a static.
    let p = unsafe { (&raw const L1S[n]) as usize as u32 };
    p | 0x4a
}

/// Identity map following `layout`. The image's 1 MiB block uses 4 KiB pages: text R-X,
/// rodata R--, user text read-only at PL0, everything else RW-; page 0 is never mapped.
/// The rest of RAM is RW- sections, no-map regions are absent, everything else is Device.
pub fn mmu_enable(layout: &Layout) -> Result<(), &'static str> {
    let (ts, te) = (sym(&raw const __text_start), sym(&raw const __text_end));
    let (rs, re) = (sym(&raw const __rodata_start), sym(&raw const __rodata_end));
    let (us, ue) = user_text();
    let image_block = image_start() & !(BLOCK - 1);
    let mmfr0: u32;
    // SAFETY: read-only ID register.
    unsafe { asm!("mrc p15, 0, {0}, c0, c1, 4", out(reg) mmfr0, options(nomem, nostack)) };
    let pxn = mmfr0 & 0xf >= 4;
    // SAFETY: single-CPU early boot, MMU off, tables not yet visible to hardware.
    unsafe {
        let l1s = &mut *(&raw mut L1S);
        let l2s = &mut *(&raw mut L2S);
        for n in 0..MAX_THREADS {
            let l2 = &mut l2s[n].0;
            for (i, e) in l1s[n].0.iter_mut().enumerate() {
                let pa = i as u64 * MIB;
                *e = if pa == image_block {
                    pt32::table(l2.as_ptr() as usize as u32)
                } else {
                    match layout.map(pa, MIB) {
                        Mapping::Ram => pt32::section(pa as u32, Kind::Data, pxn),
                        Mapping::Device => pt32::section(pa as u32, Kind::Device, pxn),
                        Mapping::Unmapped => 0,
                    }
                };
            }
            let own = user_stack(n).0;
            for (p, e) in l2.iter_mut().enumerate() {
                let pa = image_block + p as u64 * PAGE;
                let kind = if pa >= ts && pa < te {
                    Kind::Text
                } else if pa >= rs && pa < re {
                    Kind::Rodata
                } else if pa >= us && pa < ue {
                    Kind::UserText
                } else if n != 0 && pa == own {
                    Kind::UserData
                } else {
                    match layout.map(pa, PAGE) {
                        Mapping::Ram => Kind::Data,
                        Mapping::Device => Kind::Device,
                        Mapping::Unmapped => {
                            *e = 0;
                            continue;
                        }
                    }
                };
                *e = if pa == 0 {
                    0
                } else {
                    pt32::small_page(pa as u32, kind)
                };
            }
        }
        asm!(
            "dsb",
            "mcr p15, 0, {zero}, c2, c0, 2",  // TTBCR
            "mcr p15, 0, {ttbr}, c2, c0, 0",  // TTBR0
            "mcr p15, 0, {dacr}, c3, c0, 0",  // DACR: domain 0 client
            "mcr p15, 0, {zero}, c8, c7, 0",  // TLBIALL
            "mcr p15, 0, {zero}, c7, c5, 0",  // ICIALLU
            "mcr p15, 0, {zero}, c7, c5, 6",  // BPIALL
            "dsb",
            "isb",
            "mrc p15, 0, {t}, c1, c0, 0",
            "orr {t}, {t}, {bits}",
            "mcr p15, 0, {t}, c1, c0, 0",
            "isb",
            zero = in(reg) 0u32,
            ttbr = in(reg) ttbr(0),
            dacr = in(reg) 1u32,
            bits = in(reg) (1u32 | 1 << 2 | 1 << 11 | 1 << 12 | 1 << 19 | 1 << 20), // M C Z I WXN UWXN
            t = out(reg) _,
            options(nostack)
        );
    }
    Ok(())
}

/// Switch to thread slot `n`'s address space and clear the PL0-writable thread register.
pub fn activate(n: usize) {
    // SAFETY: tables are immutable after mmu_enable; every space maps the kernel identically.
    unsafe {
        asm!("dsb", "mcr p15, 0, {t}, c2, c0, 0", "isb",
             "mcr p15, 0, {z}, c8, c7, 0", "mcr p15, 0, {z}, c7, c5, 6", "dsb", "isb",
             "mcr p15, 0, {z}, c13, c0, 2",
             t = in(reg) ttbr(n), z = in(reg) 0u32, options(nostack));
    }
}

// Program loading is AArch64 only.
// Beyond any 32-bit address, so no pointer is ever taken for a program window.
pub const USER_BASE: u64 = 1 << 48;
pub const USER_WINDOW: u64 = 1 << 20;
pub fn user_map(_slot: usize, _va: u64, _pa: u64, _w: bool, _x: bool) -> KernelResult<()> {
    Err(KernelError::Unsupported)
}
pub fn user_lookup(_slot: usize, _va: u64) -> Option<(u64, bool)> {
    None
}
pub fn user_unmap_all(_slot: usize, _free: impl FnMut(u64)) {}
pub fn publish_tables() {}
pub fn sync_instruction_memory(_pa: u64) {}

// GICv3 is only supported on AArch64; ARMv7 phones use GICv2.
pub fn mpidr_affinity() -> u32 {
    0
}
pub fn gicv3_cpu_init() -> Result<(), &'static str> {
    Err("GICv3 is not supported on ARMv7")
}
pub fn gicv3_ack() -> u32 {
    1023
}
pub fn gicv3_eoi(_id: u32) {}
