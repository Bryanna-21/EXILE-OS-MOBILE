//! SDIO card functions: CMD52/CMD53 argument encoding and response checking over a host
//! controller supplied by the port. Many phone Wi-Fi chips sit on this bus.

use crate::error::{KernelError, Result};

/// The host controller. Command issue and data transfer are SoC-specific.
pub trait SdioHost {
    /// Issue CMD52 and return the 32-bit R5 response.
    fn cmd52(&mut self, argument: u32) -> Result<u32>;
    fn cmd53_read(&mut self, argument: u32, into: &mut [u8]) -> Result<u32>;
    fn cmd53_write(&mut self, argument: u32, from: &[u8]) -> Result<u32>;
}

const MAX_ADDRESS: u32 = 0x1_ffff;
const CCCR_IO_ENABLE: u32 = 0x02;
const CCCR_IO_READY: u32 = 0x03;

fn base(write: bool, function: u8, address: u32) -> Result<u32> {
    if function > 7 || address > MAX_ADDRESS {
        return Err(KernelError::InvalidArgument);
    }
    Ok((write as u32) << 31 | (function as u32) << 28 | address << 9)
}

pub fn cmd52_argument(write: bool, function: u8, address: u32, data: u8) -> Result<u32> {
    Ok(base(write, function, address)? | if write { data as u32 } else { 0 })
}

/// Byte-mode CMD53 with an incrementing address, 1 to 512 bytes.
pub fn cmd53_argument(write: bool, function: u8, address: u32, len: usize) -> Result<u32> {
    if len == 0 || len > 512 {
        return Err(KernelError::InvalidArgument);
    }
    // A count of 512 is encoded as zero.
    Ok(base(write, function, address)? | 1 << 26 | (len as u32 & 0x1ff))
}

/// Turn the R5 flag bits into a result; returns the data byte.
pub fn check_r5(response: u32) -> Result<u8> {
    let flags = (response >> 8) as u8;
    if flags & (0x80 | 0x40 | 0x08) != 0 {
        Err(KernelError::Io)
    } else if flags & (0x02 | 0x01) != 0 {
        Err(KernelError::InvalidArgument)
    } else {
        Ok(response as u8)
    }
}

pub struct SdioCard<H: SdioHost> {
    host: H,
}

impl<H: SdioHost> SdioCard<H> {
    pub fn new(host: H) -> Self {
        SdioCard { host }
    }

    pub fn read_byte(&mut self, function: u8, address: u32) -> Result<u8> {
        let arg = cmd52_argument(false, function, address, 0)?;
        check_r5(self.host.cmd52(arg)?)
    }

    pub fn write_byte(&mut self, function: u8, address: u32, value: u8) -> Result<()> {
        let arg = cmd52_argument(true, function, address, value)?;
        check_r5(self.host.cmd52(arg)?).map(drop)
    }

    pub fn read(&mut self, function: u8, address: u32, into: &mut [u8]) -> Result<()> {
        let arg = cmd53_argument(false, function, address, into.len())?;
        check_r5(self.host.cmd53_read(arg, into)?).map(drop)
    }

    pub fn write(&mut self, function: u8, address: u32, from: &[u8]) -> Result<()> {
        let arg = cmd53_argument(true, function, address, from.len())?;
        check_r5(self.host.cmd53_write(arg, from)?).map(drop)
    }

    /// Power up I/O function 1..=7 and wait until the card says it is ready.
    pub fn enable_function(&mut self, function: u8, polls: u32) -> Result<()> {
        if !(1..=7).contains(&function) {
            return Err(KernelError::InvalidArgument);
        }
        let bit = 1 << function;
        let enabled = self.read_byte(0, CCCR_IO_ENABLE)?;
        self.write_byte(0, CCCR_IO_ENABLE, enabled | bit)?;
        for _ in 0..polls {
            if self.read_byte(0, CCCR_IO_READY)? & bit != 0 {
                return Ok(());
            }
        }
        Err(KernelError::Timeout)
    }
}
