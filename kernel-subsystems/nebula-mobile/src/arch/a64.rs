//! AArch64 layer: trap frame, MMU with one address space per thread slot, timer, PSCI.
use crate::kernel::{Event, FaultKind};
use core::arch::{asm, global_asm};
use nebula_core::error::{KernelError, Result as KernelResult};
use nebula_core::fdt::PsciConduit;
use nebula_core::layout::{Layout, Mapping};
use nebula_core::pt::{self, Kind};
use nebula_core::sched::MAX_THREADS;

global_asm!(include_str!("a64_boot.S"));
global_asm!(include_str!("a64_user.S"));

pub const NAME: &str = "AArch64";
pub const FRAME_BYTES: usize = 288;
pub const MAX_RAM: u64 = 1 << 30;
pub const BLOCK: u64 = 2 << 20;
/// First address the page tables cannot reach (39-bit space).
pub const ADDR_LIMIT: u64 = 1 << 39;
const PAGE: u64 = 4096;
/// Where loaded programs live: far above any physical RAM in the identity map.
pub const USER_BASE: u64 = 0x40_0000_0000;
pub const USER_WINDOW: u64 = 2 << 20;

#[repr(C)]
pub struct Frame {
    x: [u64; 31],
    sp_el0: u64,
    elr: u64,
    spsr: u64,
}

impl Frame {
    /// Build the initial context. `user_sp` selects EL0; otherwise EL1h.
    pub fn init(&mut self, entry: usize, arg: usize, exit: usize, user_sp: Option<u64>) {
        self.x[0] = arg as u64;
        self.x[30] = exit as u64;
        self.elr = entry as u64;
        match user_sp {
            Some(sp) => {
                self.sp_el0 = sp;
                self.spsr = 0x0; // EL0t, interrupts enabled
            }
            None => self.spsr = 0x5, // EL1h, interrupts enabled
        }
    }
    pub fn syscall_args(&self) -> (u64, [u64; 3]) {
        (self.x[8], [self.x[0], self.x[1], self.x[2]])
    }
    pub fn set_ret(&mut self, v: u64) {
        self.x[0] = v;
    }
    pub fn skip_instruction(&mut self) {
        self.elr += 4;
    }
    pub fn return_to_caller(&mut self) {
        self.elr = self.x[30];
    }
    pub fn describe(&self) {
        kprintln!(
            "  ESR={:#x} ELR={:#x} FAR={:#x} SPSR={:#x}",
            esr(),
            self.elr,
            far(),
            self.spsr
        );
    }
}

pub fn classify(slot: usize) -> (Event, bool) {
    let from_user = slot >= 8;
    let ev = match slot {
        5 | 9 => Event::Irq,
        4 | 8 => {
            let e = esr();
            let perm = e & 0x3c == 0x0c;
            let unmapped = e & 0x3c == 0x04; // translation fault, any level
            match e >> 26 {
                0x15 => Event::Syscall,
                0x24 | 0x25 if perm => Event::Fault(FaultKind::PermData),
                0x20 | 0x21 if perm => Event::Fault(FaultKind::PermExec),
                0x24 | 0x25 if unmapped => Event::Fault(FaultKind::Unmapped),
                _ => Event::Fault(FaultKind::Other),
            }
        }
        _ => Event::Fault(FaultKind::Other),
    };
    (ev, from_user)
}

#[unsafe(no_mangle)]
pub extern "C" fn trap_entry(f: *mut Frame, slot: usize) -> *mut Frame {
    let (ev, from_user) = classify(slot);
    crate::kernel::on_trap(f, ev, from_user)
}

/// Runs on the incoming thread's stack after every trap.
#[unsafe(no_mangle)]
pub extern "C" fn trap_exit() {
    crate::kernel::unlock_kernel();
}

/// Logical CPU number, set by the boot code.
pub fn cpu_id() -> usize {
    let v: u64;
    // SAFETY: read-only access to a register only the boot code writes.
    unsafe { asm!("mrs {0}, tpidr_el1", out(reg) v, options(nomem, nostack)) };
    v as usize
}

/// This core's affinity value in the form the device tree and PSCI use.
pub fn mpidr() -> u64 {
    let v: u64;
    // SAFETY: read-only register.
    unsafe { asm!("mrs {0}, mpidr_el1", out(reg) v, options(nomem, nostack)) };
    v & 0xff_00ff_ffff
}

#[repr(C, align(64))] // one cache line
struct BootParams([u64; 4]);

/// What a starting core needs before it can turn its MMU on: MAIR, TCR, TTBR0, SCTLR bits.
#[unsafe(no_mangle)]
static mut SECONDARY_BOOT: BootParams = BootParams([0; 4]);

/// Ask firmware to start the core `hardware_id` as logical CPU `cpu`.
pub fn start_cpu(c: PsciConduit, cpu: usize, hardware_id: u64) -> KernelResult<()> {
    unsafe extern "C" {
        fn secondary_entry();
    }
    const CPU_ON: u32 = 0xc400_0003;
    let entry = secondary_entry as *const () as u64;
    match psci(c, CPU_ON, [hardware_id, entry, cpu as u64]) as i32 {
        0 => Ok(()),
        -1 => Err(KernelError::Unsupported),
        -4 => Err(KernelError::Busy), // already on
        _ => Err(KernelError::Io),
    }
}

macro_rules! rdsys {
    ($name:ident, $reg:literal) => {
        pub fn $name() -> u64 {
            let v: u64;
            // SAFETY: read-only system register access at EL1.
            unsafe { asm!(concat!("mrs {0}, ", $reg), out(reg) v, options(nomem, nostack)) };
            v
        }
    };
}
rdsys!(esr, "esr_el1");
rdsys!(far, "far_el1");
rdsys!(sctlr, "sctlr_el1");
rdsys!(current_el, "CurrentEL");
rdsys!(timer_freq, "cntfrq_el0");

pub fn privilege() -> u64 {
    current_el() >> 2
}

pub fn protection_ok() -> bool {
    let want = 1 | 1 << 2 | 1 << 12 | 1 << 19; // M C I WXN
    sctlr() & want == want
}

pub fn counter() -> u64 {
    let v: u64;
    // SAFETY: read-only counter.
    unsafe { asm!("isb", "mrs {0}, cntpct_el0", out(reg) v, options(nomem, nostack)) };
    v
}

pub fn timer_arm(reload: u64) {
    // SAFETY: programs the EL1 physical timer: TVAL then ENABLE.
    unsafe {
        asm!("msr cntp_tval_el0, {0}", "msr cntp_ctl_el0, {1}", "isb",
             in(reg) reload, in(reg) 1u64, options(nomem, nostack));
    }
}

pub fn irq_save() -> usize {
    let d: usize;
    // SAFETY: masks IRQs; restored by irq_restore. Not nomem: acts as a compiler barrier.
    unsafe { asm!("mrs {0}, daif", "msr daifset, #2", out(reg) d, options(nostack)) };
    d
}

pub fn irq_restore(d: usize) {
    if d & 0x80 == 0 {
        // SAFETY: IRQs were enabled when irq_save ran.
        unsafe { asm!("msr daifclr, #2", options(nostack)) };
    }
}

pub fn enable_irqs() {
    // SAFETY: caller has finished the setup the handlers rely on.
    unsafe { asm!("msr daifclr, #2", options(nostack)) };
}

pub fn wfi() {
    // SAFETY: idle instruction.
    unsafe { asm!("wfi", options(nomem, nostack)) };
}

pub fn syscall(n: u64, a: u64) -> u64 {
    let r: u64;
    // SAFETY: SVC re-enters through the vector table; all registers are restored.
    unsafe { asm!("svc #0", in("x8") n, inlateout("x0") a => r, options(nostack)) };
    r
}

pub fn psci(c: PsciConduit, fid: u32, args: [u64; 3]) -> u32 {
    let mut r = fid as u64;
    let [a, b, d] = args;
    // SAFETY: SMCCC call; clobber_abi covers registers the firmware may use.
    unsafe {
        match c {
            PsciConduit::Hvc => asm!("hvc #0", inout("x0") r, in("x1") a, in("x2") b,
                                     in("x3") d, clobber_abi("C"), options(nostack)),
            PsciConduit::Smc => asm!("smc #0", inout("x0") r, in("x1") a, in("x2") b,
                                     in("x3") d, clobber_abi("C"), options(nostack)),
            PsciConduit::Absent => return u32::MAX,
        }
    }
    r as u32
}

pub fn park() -> ! {
    loop {
        // SAFETY: park with interrupts masked.
        unsafe { asm!("msr daifset, #0xf", "wfe", options(nomem, nostack)) };
    }
}

// ---- MMU -----------------------------------------------------------------------------
#[repr(C, align(4096))]
#[derive(Clone, Copy)]
struct Table([u64; 512]);

/// Three levels per address space. Space 0 is kernel-only; space n additionally exposes
/// thread slot n's own stack page to EL0.
#[repr(C)]
#[derive(Clone, Copy)]
struct Space {
    l1: Table,
    l2: Table,
    l3: Table,
}
const EMPTY: Table = Table([0; 512]);
/// The second and third levels of each slot's program window.
static mut UL2: [Table; MAX_THREADS] = [EMPTY; MAX_THREADS];
static mut UL3: [Table; MAX_THREADS] = [EMPTY; MAX_THREADS];
static mut SPACES: [Space; MAX_THREADS] = [Space {
    l1: EMPTY,
    l2: EMPTY,
    l3: EMPTY,
}; MAX_THREADS];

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
    p as u64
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
    let base = (&raw const USTACKS) as u64 + slot as u64 * PAGE;
    (base, base + PAGE)
}

/// Identity map following `layout`. The image's 2 MiB block uses 4 KiB pages: text R-X,
/// rodata R--, user text R-X at EL0 only, everything else RW-; page 0 is never mapped.
/// The rest of RAM is RW- blocks, no-map regions are absent, everything else is Device.
pub fn mmu_enable(layout: &Layout) -> Result<(), &'static str> {
    let (ts, te) = (sym(&raw const __text_start), sym(&raw const __text_end));
    let (rs, re) = (sym(&raw const __rodata_start), sym(&raw const __rodata_end));
    let (us, ue) = user_text();
    let image = image_start();
    if image >= ADDR_LIMIT {
        return Err("image above the mapped address space");
    }
    let l1_index = (image >> 30) as usize;
    let user_index = (USER_BASE >> 30) as usize;
    if l1_index == user_index {
        return Err("image overlaps the program window");
    }
    let window = (image >> 30) << 30;
    let image_block = image & !(BLOCK - 1);
    // SAFETY: single-CPU early boot, MMU off, tables not yet visible to hardware.
    unsafe {
        let spaces = &mut *(&raw mut SPACES);
        for (n, s) in spaces.iter_mut().enumerate() {
            for (i, e) in s.l1.0.iter_mut().enumerate() {
                let pa = (i as u64) << 30;
                *e = if i == l1_index {
                    pt::table_desc(s.l2.0.as_ptr() as u64)
                } else if layout.map(pa, 1 << 30) == Mapping::Unmapped {
                    0
                } else {
                    pt::block_desc(pa, Kind::Device)
                };
            }
            let ul2 = &mut (*(&raw mut UL2))[n];
            ul2.0[0] = pt::table_desc((&raw const UL3[n]) as u64);
            s.l1.0[user_index] = if n == 0 {
                0
            } else {
                pt::table_desc(ul2.0.as_ptr() as u64)
            };
            for (i, e) in s.l2.0.iter_mut().enumerate() {
                let pa = window + i as u64 * BLOCK;
                *e = if pa == image_block {
                    pt::table_desc(s.l3.0.as_ptr() as u64)
                } else {
                    match layout.map(pa, BLOCK) {
                        Mapping::Ram => pt::block_desc(pa, Kind::Data),
                        Mapping::Device => pt::block_desc(pa, Kind::Device),
                        Mapping::Unmapped => 0,
                    }
                };
            }
            let own = user_stack(n).0;
            for (p, e) in s.l3.0.iter_mut().enumerate() {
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
                *e = if pa == 0 { 0 } else { pt::page_desc(pa, kind) };
            }
        }
        let parange: u64;
        asm!("mrs {0}, id_aa64mmfr0_el1", out(reg) parange, options(nomem, nostack));
        let tcr = pt::tcr(parange & 0xf);
        let ttbr = spaces[0].l1.0.as_ptr() as u64;
        let bits: u64 = 1 | 1 << 2 | 1 << 3 | 1 << 12 | 1 << 19; // M C SA I WXN
        asm!(
            "msr mair_el1, {mair}",
            "msr tcr_el1, {tcr}",
            "msr ttbr0_el1, {ttbr}",
            "dsb ish",
            "isb",
            "tlbi vmalle1",
            "ic iallu",
            "dsb ish",
            "isb",
            "mrs {t}, sctlr_el1",
            "orr {t}, {t}, {bits}",
            "msr sctlr_el1, {t}",
            "isb",
            mair = in(reg) pt::MAIR,
            tcr = in(reg) tcr,
            ttbr = in(reg) ttbr,
            bits = in(reg) bits,
            t = out(reg) _,
            options(nostack)
        );
        // Secondary cores read this with their caches off: push it to memory.
        let params = &raw mut SECONDARY_BOOT;
        params.write_volatile(BootParams([pt::MAIR, tcr, ttbr, bits]));
        asm!("dc civac, {0}", "dsb sy", in(reg) params as u64, options(nostack));
    }
    Ok(())
}

/// Switch to thread slot `n`'s address space (0 = kernel only) and clear the EL0-writable
/// thread register so it cannot carry data between processes.
pub fn activate(n: usize) {
    // SAFETY: tables are immutable after mmu_enable; every space maps the kernel identically.
    unsafe {
        let ttbr = (*(&raw const SPACES))[n].l1.0.as_ptr() as u64;
        asm!("dsb ish", "msr ttbr0_el1, {0}", "isb", "tlbi vmalle1", "dsb ish", "isb",
             "msr tpidr_el0, xzr", in(reg) ttbr, options(nostack));
    }
}

// ---- program windows ------------------------------------------------------------------
fn window_index(va: u64) -> Option<usize> {
    let off = va.checked_sub(USER_BASE)?;
    (off < USER_WINDOW).then_some((off / PAGE) as usize)
}

fn entry_of(slot: usize, index: usize) -> *mut u64 {
    // SAFETY: only computes an address; `slot` and `index` are bounds-checked.
    unsafe { &raw mut (*(&raw mut UL3))[slot].0[index] }
}

/// Map frame `pa` at `va` in `slot`'s window. Call with the kernel lock held.
pub fn user_map(slot: usize, va: u64, pa: u64, write: bool, execute: bool) -> KernelResult<()> {
    let index = window_index(va).ok_or(KernelError::InvalidArgument)?;
    if slot == 0 || slot >= MAX_THREADS || (write && execute) {
        return Err(KernelError::InvalidArgument);
    }
    let kind = match (write, execute) {
        (true, _) => Kind::UserData,
        (false, true) => Kind::UserText,
        (false, false) => Kind::UserRodata,
    };
    let e = entry_of(slot, index);
    // SAFETY: the kernel lock serialises table updates.
    unsafe {
        if e.read_volatile() != 0 {
            return Err(KernelError::AlreadyExists);
        }
        e.write_volatile(pt::page_desc(pa, kind));
    }
    Ok(())
}

/// The frame and writability of the page mapped at `va`, if any.
pub fn user_lookup(slot: usize, va: u64) -> Option<(u64, bool)> {
    let index = window_index(va)?;
    if slot >= MAX_THREADS {
        return None;
    }
    // SAFETY: the kernel lock serialises table updates.
    let d = unsafe { entry_of(slot, index).read_volatile() };
    (d != 0).then_some((d & pt::ADDR_MASK, d & pt::AP_RO == 0))
}

/// Unmap the whole window, handing each frame to `free`.
pub fn user_unmap_all(slot: usize, mut free: impl FnMut(u64)) {
    for index in 0..(USER_WINDOW / PAGE) as usize {
        let e = entry_of(slot, index);
        // SAFETY: the kernel lock is held and no CPU is running this slot.
        unsafe {
            let d = e.read_volatile();
            if d != 0 {
                e.write_volatile(0);
                free(d & pt::ADDR_MASK);
            }
        }
    }
    publish_tables();
}

/// Make table writes visible to every core's walker and drop stale translations.
pub fn publish_tables() {
    // SAFETY: barriers and an inner-shareable TLB invalidate.
    unsafe {
        asm!(
            "dsb ishst",
            "tlbi vmalle1is",
            "dsb ish",
            "isb",
            options(nostack)
        )
    };
}

/// Code was just written through the data cache: make instruction fetch see it.
pub fn sync_instruction_memory(pa: u64) {
    let ctr: u64;
    // SAFETY: read-only register.
    unsafe { asm!("mrs {0}, ctr_el0", out(reg) ctr, options(nomem, nostack)) };
    let data_line = 4u64 << ((ctr >> 16) & 0xf);
    // SAFETY: cache maintenance by address on a mapped page.
    unsafe {
        for a in (pa..pa + PAGE).step_by(data_line as usize) {
            asm!("dc cvau, {0}", in(reg) a, options(nostack));
        }
        asm!("dsb ish", options(nostack));
        // The instruction cache may be tagged by the user address, so drop all of it.
        asm!("ic ialluis", "dsb ish", "isb", options(nostack));
    }
}

/// Encoding of a bare "return" instruction, used by the execute-from-data probe.
pub const RETURN_INSN: u32 = 0xd65f_03c0;

// ---- GICv3 CPU interface (system registers) -------------------------------------------
pub fn mpidr_affinity() -> u32 {
    let v: u64;
    // SAFETY: read-only register.
    unsafe { asm!("mrs {0}, mpidr_el1", out(reg) v, options(nomem, nostack)) };
    ((v >> 32 & 0xff) << 24 | (v & 0x00ff_ffff)) as u32
}

pub fn gicv3_cpu_init() -> Result<(), &'static str> {
    let sre: u64;
    // SAFETY: enables the system-register interface (EL2 allowed it at boot), then
    // unmasks all priorities and group 1 on this CPU.
    unsafe {
        asm!("mrs {0}, S3_0_C12_C12_5", "orr {0}, {0}, #1", "msr S3_0_C12_C12_5, {0}", "isb",
             "mrs {0}, S3_0_C12_C12_5", out(reg) sre, options(nostack));
        if sre & 1 == 0 {
            return Err("GIC system registers are disabled by higher firmware");
        }
        asm!("msr S3_0_C4_C6_0, {pmr}", "msr S3_0_C12_C12_4, xzr", "msr S3_0_C12_C12_7, {one}", "isb",
             pmr = in(reg) 0xffu64, one = in(reg) 1u64, options(nostack));
    }
    Ok(())
}

pub fn gicv3_ack() -> u32 {
    let v: u64;
    // SAFETY: ICC_IAR1_EL1 acknowledges the highest pending group 1 interrupt.
    unsafe { asm!("mrs {0}, S3_0_C12_C12_0", "dsb sy", out(reg) v, options(nostack)) };
    (v & 0x00ff_ffff) as u32
}

pub fn gicv3_eoi(id: u32) {
    // SAFETY: ICC_EOIR1_EL1 for an ID previously returned by gicv3_ack.
    unsafe { asm!("msr S3_0_C12_C12_1, {0}", "isb", in(reg) id as u64, options(nostack)) };
}
