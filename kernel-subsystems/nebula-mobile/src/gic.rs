//! GICv2 (both architectures) and GICv3 (AArch64). Only the timer interrupt is enabled;
//! everything the bootloader left enabled or pending is cleared first.
use crate::arch;
use nebula_core::fdt::GicKind;

const SPINS: u32 = 1_000_000;

fn read(a: usize) -> u32 {
    // SAFETY: a GIC register inside the Device-mapped window from the device tree.
    unsafe { core::ptr::read_volatile(a as *const u32) }
}
fn write(a: usize, v: u32) {
    // SAFETY: as above.
    unsafe { core::ptr::write_volatile(a as *mut u32, v) }
}

fn wait(mut done: impl FnMut() -> bool) -> Result<(), &'static str> {
    (0..SPINS)
        .any(|_| done())
        .then_some(())
        .ok_or("GIC did not respond")
}

/// Enable one private interrupt at priority 0x80 in a set of banked registers.
fn enable_private(base: usize, irq: u32) {
    let at = base + 0x400 + (irq as usize / 4) * 4;
    let shift = (irq % 4) * 8;
    write(at, (read(at) & !(0xff << shift)) | (0x80 << shift));
    write(base + 0x100, 1 << irq);
}

#[derive(Clone, Copy)]
pub enum Gic {
    V2 { dist: usize, cpu: usize },
    V3 { redist: u64, redist_size: u64 },
}

impl Gic {
    /// Set up the distributor, then the calling (boot) core.
    pub fn init(kind: GicKind, irq: u32) -> Result<Gic, &'static str> {
        if !(16..32).contains(&irq) {
            return Err("timer interrupt is not a private interrupt");
        }
        let limit = arch::ADDR_LIMIT;
        let gic = match kind {
            GicKind::V2 { dist, cpu } if dist < limit && cpu < limit => {
                let d = dist as usize;
                write(d, 0);
                for i in 1..=(read(d + 4) as usize & 0x1f) {
                    write(d + 0x180 + 4 * i, u32::MAX); // disable
                    write(d + 0x280 + 4 * i, u32::MAX); // clear pending
                }
                write(d, 1);
                Gic::V2 {
                    dist: d,
                    cpu: cpu as usize,
                }
            }
            GicKind::V3 {
                dist,
                redist,
                redist_size,
            } if dist < limit && redist < limit => {
                let d = dist as usize;
                let sync = || wait(|| read(d) & (1 << 31) == 0);
                write(d, 0);
                sync()?;
                for i in 1..=(read(d + 4) as usize & 0x1f) {
                    write(d + 0x180 + 4 * i, u32::MAX);
                    write(d + 0x280 + 4 * i, u32::MAX);
                    write(d + 0x80 + 4 * i, u32::MAX); // group 1
                }
                write(d, 1 << 4); // affinity routing
                sync()?;
                write(d, 1 << 4 | 1 << 1); // and group 1
                sync()?;
                Gic::V3 {
                    redist,
                    redist_size,
                }
            }
            _ => return Err("no usable GIC in the device tree"),
        };
        gic.init_cpu(irq)?;
        Ok(gic)
    }

    /// Per-core state: private interrupts and the CPU interface. Every core runs this.
    pub fn init_cpu(&self, irq: u32) -> Result<(), &'static str> {
        match *self {
            Gic::V2 { dist, cpu } => {
                // The first word of each of these registers is banked per core.
                write(dist + 0x180, u32::MAX);
                write(dist + 0x280, u32::MAX);
                enable_private(dist, irq);
                write(cpu + 0x04, 0xff); // priority mask
                write(cpu, 1);
                Ok(())
            }
            Gic::V3 {
                redist,
                redist_size,
            } => {
                let rd = Self::find_redistributor(redist, redist_size)?;
                write(rd + 0x14, read(rd + 0x14) & !(1 << 1)); // wake
                wait(|| read(rd + 0x14) & (1 << 2) == 0)?;
                let sgi = rd + 0x1_0000;
                write(sgi + 0x80, u32::MAX);
                write(sgi + 0x180, u32::MAX);
                write(sgi + 0x280, u32::MAX);
                enable_private(sgi, irq);
                arch::gicv3_cpu_init()
            }
        }
    }

    /// Each core has its own redistributor frame; the boot core need not be the first.
    fn find_redistributor(base: u64, size: u64) -> Result<usize, &'static str> {
        let me = arch::mpidr_affinity();
        let mut at = base;
        while at < base.saturating_add(size) && at < arch::ADDR_LIMIT {
            let rd = at as usize;
            let typer = read(rd + 8);
            if read(rd + 12) == me {
                return Ok(rd);
            }
            if typer & (1 << 4) != 0 {
                break; // last frame
            }
            at += if typer & (1 << 1) != 0 {
                0x4_0000
            } else {
                0x2_0000
            };
        }
        Err("no GIC redistributor for this core")
    }

    pub fn ack(&self) -> u32 {
        match *self {
            Gic::V2 { cpu, .. } => read(cpu + 0x0c) & 0x3ff,
            Gic::V3 { .. } => arch::gicv3_ack(),
        }
    }

    pub fn eoi(&self, id: u32) {
        match *self {
            Gic::V2 { cpu, .. } => write(cpu + 0x10, id),
            Gic::V3 { .. } => arch::gicv3_eoi(id),
        }
    }
}
