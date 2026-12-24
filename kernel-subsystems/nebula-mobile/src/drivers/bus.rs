//! The boundary between drivers and a particular SoC.

use crate::error::Result;

/// An I2C controller as a driver sees it. No SoC implementation is included: a port
/// implements this for its own controller (for example Qualcomm QUP/GENI or MediaTek I2C).
pub trait I2c {
    fn write(&mut self, address: u8, bytes: &[u8]) -> Result<()>;
    /// Write `out`, then read into `input` after a repeated start.
    fn write_read(&mut self, address: u8, out: &[u8], input: &mut [u8]) -> Result<()>;
}

/// 32-bit register access to one device.
pub trait RegisterIo {
    fn read32(&mut self, offset: usize) -> u32;
    fn write32(&mut self, offset: usize, value: u32);
}

/// Real memory-mapped registers.
pub struct Mmio {
    base: usize,
}

impl Mmio {
    /// # Safety
    /// `base` must be the start of a device's register block, mapped as device memory for
    /// as long as this value lives, and not driven by anything else.
    pub const unsafe fn new(base: usize) -> Self {
        Mmio { base }
    }
}

impl RegisterIo for Mmio {
    fn read32(&mut self, offset: usize) -> u32 {
        // SAFETY: guaranteed by the contract of `new`; drivers use offsets inside the block.
        unsafe { core::ptr::read_volatile((self.base + offset) as *const u32) }
    }
    fn write32(&mut self, offset: usize, value: u32) {
        // SAFETY: as above.
        unsafe { core::ptr::write_volatile((self.base + offset) as *mut u32, value) }
    }
}
