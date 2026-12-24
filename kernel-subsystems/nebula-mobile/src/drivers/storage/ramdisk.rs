//! A block device over a byte slice.

use super::{BlockDevice, SECTOR, check_range};
use crate::error::Result;

pub struct RamDisk<'a> {
    data: &'a mut [u8],
}

impl<'a> RamDisk<'a> {
    pub fn new(data: &'a mut [u8]) -> Self {
        RamDisk { data }
    }
}

impl BlockDevice for RamDisk<'_> {
    fn sector_count(&self) -> u64 {
        (self.data.len() / SECTOR) as u64
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<()> {
        check_range(self.sector_count(), lba, buf.len())?;
        let at = lba as usize * SECTOR;
        buf.copy_from_slice(&self.data[at..at + buf.len()]);
        Ok(())
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<()> {
        check_range(self.sector_count(), lba, buf.len())?;
        let at = lba as usize * SECTOR;
        self.data[at..at + buf.len()].copy_from_slice(buf);
        Ok(())
    }
}
