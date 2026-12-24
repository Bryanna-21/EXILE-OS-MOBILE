//! Block storage: 512-byte sectors.
//!
//! * [`virtio_blk`]: QEMU's virtual disk; used end to end by the kernel self-test.
//! * [`sdhci`]: standard SD host controller, for eMMC. Tested only against a model and
//!   deliberately not attached automatically.
//! * [`ramdisk`]: memory-backed, for tests.
//!
//! There is no UFS driver.

pub mod ramdisk;
pub mod sdhci;
pub mod virtio_blk;

use crate::error::{KernelError, Result};

pub const SECTOR: usize = 512;

pub trait BlockDevice {
    fn sector_count(&self) -> u64;
    /// Fill `buf` (a whole number of sectors) starting at sector `lba`.
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<()>;
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<()>;
    /// Ensure completed writes are on the medium.
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

/// Validate a transfer of `len` bytes and return its sector count.
pub fn check_range(total: u64, lba: u64, len: usize) -> Result<u64> {
    if len == 0 || !len.is_multiple_of(SECTOR) {
        return Err(KernelError::InvalidArgument);
    }
    let n = (len / SECTOR) as u64;
    match lba.checked_add(n) {
        Some(end) if end <= total => Ok(n),
        _ => Err(KernelError::InvalidArgument),
    }
}
