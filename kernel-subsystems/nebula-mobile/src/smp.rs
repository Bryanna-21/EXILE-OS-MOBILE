//! Secondary core bring-up through PSCI `CPU_ON`, and the entry point they arrive at.
//!
//! Each core has its own boot/idle stack, interrupt-controller interface, timer, current
//! thread and active address space. They share one run queue under the kernel lock.

use crate::arch;
use crate::kernel;
use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use nebula_core::fdt::{Platform, PsciConduit};
use nebula_core::percpu::CpuMap;

/// Bit `n` set once logical CPU `n` is ready to schedule.
static ONLINE: AtomicUsize = AtomicUsize::new(1);

pub fn online_count() -> usize {
    ONLINE.load(SeqCst).count_ones() as usize
}

/// Start the other cores one at a time; returns how many are online. A core that does not
/// appear is reported and left out: the system carries on without it.
pub fn start_secondaries(info: &Platform) -> usize {
    // Multi-core is AArch64 only.
    if cfg!(not(target_arch = "aarch64")) || info.psci == PsciConduit::Absent {
        return 1;
    }
    let map = CpuMap::new(arch::mpidr(), info.cpu_ids());
    for cpu in 1..map.count() {
        let Ok(id) = map.hardware_id(cpu) else { break };
        if let Err(e) = arch::start_cpu(info.psci, cpu, id) {
            kprintln!("smp: cpu {cpu} (mpidr {id:#x}) not started: {e:?}");
            continue;
        }
        // Wait up to a second.
        let limit = arch::counter() + kernel::tick_reload() * kernel::HZ;
        while ONLINE.load(SeqCst) & (1 << cpu) == 0 {
            if arch::counter() > limit {
                kprintln!("smp: cpu {cpu} did not come online");
                break;
            }
            core::hint::spin_loop();
        }
    }
    online_count()
}

/// First Rust code on a secondary core: MMU already on, running on its own stack.
#[cfg(target_arch = "aarch64")]
#[unsafe(no_mangle)]
pub extern "C" fn ksecondary(cpu: usize) -> ! {
    let Some((gic, irq)) = kernel::interrupt_controller() else {
        arch::park()
    };
    if let Err(e) = gic.init_cpu(irq) {
        kprintln!("smp: cpu {cpu}: {e}");
        arch::park();
    }
    arch::timer_arm(kernel::tick_reload());
    ONLINE.fetch_or(1 << cpu, SeqCst);
    arch::enable_irqs();
    loop {
        arch::wfi(); // this context is CPU `cpu`'s idle thread
    }
}
