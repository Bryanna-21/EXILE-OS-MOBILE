//! Standard SD Host Controller, programmed I/O, single-block transfers (CMD17/CMD24).
//!
//! Assumes the bootloader has already powered and clocked the controller, initialised a
//! high-capacity card or eMMC (sector addressing) and left it in the transfer state. It
//! performs no card initialisation and no vendor-specific setup.
//!
//! **Writing to a phone's eMMC can destroy it.** Nothing in the kernel constructs this
//! driver; a port must do so explicitly.

use super::{BlockDevice, SECTOR, check_range};
use crate::drivers::bus::RegisterIo;
use crate::error::{KernelError, Result};

const BLOCK_SIZE_COUNT: usize = 0x04;
const ARGUMENT: usize = 0x08;
const MODE_COMMAND: usize = 0x0c;
const BUFFER: usize = 0x20;
const PRESENT: usize = 0x24;
const INT_STATUS: usize = 0x30;
const INT_ENABLE: usize = 0x34;

const CMD_INHIBIT: u32 = 1 << 0;
const DAT_INHIBIT: u32 = 1 << 1;

const COMMAND_DONE: u32 = 1 << 0;
const TRANSFER_DONE: u32 = 1 << 1;
const WRITE_READY: u32 = 1 << 4;
const READ_READY: u32 = 1 << 5;
const ANY_ERROR: u32 = 0xffff_8000;

/// R1 response, CRC and index checks, data present.
const DATA_FLAGS: u32 = 0x3a;
const CMD_READ: u32 = (17 << 8 | DATA_FLAGS) << 16;
const CMD_WRITE: u32 = (24 << 8 | DATA_FLAGS) << 16;
const DIRECTION_READ: u32 = 1 << 4;

const SPINS: u32 = 10_000_000;

pub struct Sdhci<R: RegisterIo> {
    regs: R,
    sectors: u64,
}

impl<R: RegisterIo> Sdhci<R> {
    /// `sectors` is the capacity, which this driver does not discover.
    pub fn new(mut regs: R, sectors: u64) -> Self {
        regs.write32(INT_ENABLE, u32::MAX);
        Sdhci { regs, sectors }
    }

    fn wait_idle(&mut self) -> Result<()> {
        (0..SPINS)
            .any(|_| self.regs.read32(PRESENT) & (CMD_INHIBIT | DAT_INHIBIT) == 0)
            .then_some(())
            .ok_or(KernelError::Timeout)
    }

    fn wait_for(&mut self, bit: u32) -> Result<()> {
        for _ in 0..SPINS {
            let status = self.regs.read32(INT_STATUS);
            if status & ANY_ERROR != 0 {
                self.regs.write32(INT_STATUS, status);
                return Err(KernelError::Io);
            }
            if status & bit != 0 {
                self.regs.write32(INT_STATUS, bit); // write one to clear
                return Ok(());
            }
        }
        Err(KernelError::Timeout)
    }

    fn start(&mut self, lba: u64, command: u32) -> Result<()> {
        let lba = u32::try_from(lba).map_err(|_| KernelError::InvalidArgument)?;
        self.wait_idle()?;
        self.regs.write32(INT_STATUS, u32::MAX);
        self.regs.write32(BLOCK_SIZE_COUNT, 1 << 16 | SECTOR as u32);
        self.regs.write32(ARGUMENT, lba);
        self.regs.write32(MODE_COMMAND, command);
        self.wait_for(COMMAND_DONE)
    }
}

impl<R: RegisterIo> BlockDevice for Sdhci<R> {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<()> {
        check_range(self.sectors, lba, buf.len())?;
        for (i, sector) in buf.chunks_exact_mut(SECTOR).enumerate() {
            self.start(lba + i as u64, CMD_READ | DIRECTION_READ)?;
            self.wait_for(READ_READY)?;
            for word in sector.chunks_exact_mut(4) {
                word.copy_from_slice(&self.regs.read32(BUFFER).to_le_bytes());
            }
            self.wait_for(TRANSFER_DONE)?;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<()> {
        check_range(self.sectors, lba, buf.len())?;
        for (i, sector) in buf.chunks_exact(SECTOR).enumerate() {
            self.start(lba + i as u64, CMD_WRITE)?;
            self.wait_for(WRITE_READY)?;
            for word in sector.chunks_exact(4) {
                let mut w = [0; 4];
                w.copy_from_slice(word);
                self.regs.write32(BUFFER, u32::from_le_bytes(w));
            }
            self.wait_for(TRANSFER_DONE)?;
        }
        Ok(())
    }
}
