//! The mounted disk. The only disk attached automatically is a virtio-mmio block device
//! (QEMU). Phone storage is never touched: see `drivers::storage::sdhci`.

use crate::kernel;
use nebula_core::drivers::bus::{Mmio, RegisterIo};
use nebula_core::drivers::storage::BlockDevice;
use nebula_core::drivers::storage::virtio_blk::{QueueMemory, VirtioBlk};
use nebula_core::error::{KernelError, Result};
use nebula_core::fdt::Platform;
use nebula_core::fs::fat32::Fat32;
use nebula_core::fs::vfs::Vfs;

pub type Disk = Vfs<Fat32<VirtioBlk<Mmio>>>;

static mut QUEUE: QueueMemory = QueueMemory::ZERO;
static mut DISK: Option<Disk> = None;

/// Find a virtio disk and mount it. Called once during single-threaded boot.
pub fn init(info: &Platform) {
    for &base in info.virtio_mmio() {
        if base >= crate::arch::ADDR_LIMIT {
            continue;
        }
        // SAFETY: a virtio-mmio slot named by the device tree, in device-mapped memory.
        let mut regs = unsafe { Mmio::new(base as usize) };
        if regs.read32(0) != 0x7472_6976 || regs.read32(8) != 2 {
            continue; // empty slot or not a block device
        }
        // SAFETY: boot is single-threaded and only one disk is ever taken.
        let queue = unsafe { &mut *(&raw mut QUEUE) };
        let mounted = VirtioBlk::new(regs, queue).and_then(|dev| {
            let mib = dev.sector_count() >> 11;
            Fat32::mount(dev).map(|fs| (mib, fs))
        });
        match mounted {
            Ok((mib, fs)) => {
                kprintln!("disk: virtio-blk at {base:#x}, {mib} MiB, FAT32");
                // SAFETY: single-threaded boot.
                unsafe { *(&raw mut DISK) = Some(Vfs::new(fs)) };
            }
            Err(e) => kprintln!("disk: virtio-blk at {base:#x} unusable: {e:?}"),
        }
        return;
    }
}

/// Run `f` on the filesystem under the kernel lock.
pub fn with<R>(f: impl FnOnce(&mut Disk) -> Result<R>) -> Result<R> {
    kernel::locked(|| {
        // SAFETY: the kernel lock serialises all access.
        let disk = unsafe { (*(&raw mut DISK)).as_mut() };
        f(disk.ok_or(KernelError::NotFound)?)
    })
}

pub fn present() -> bool {
    with(|_| Ok(())).is_ok()
}
