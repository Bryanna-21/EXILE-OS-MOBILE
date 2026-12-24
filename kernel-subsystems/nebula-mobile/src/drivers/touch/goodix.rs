//! Goodix GT9xx (GT911, GT928 and relatives): 16-bit big-endian register addresses.

use super::{Contact, InputQueue, MAX_CONTACTS, TouchController, Tracker};
use crate::drivers::bus::I2c;
use crate::error::{KernelError, Result};

/// The two addresses the chip can strap to.
pub const ADDRESSES: [u8; 2] = [0x5d, 0x14];
const REG_PRODUCT_ID: u16 = 0x8140;
const REG_STATUS: u16 = 0x814e;
const REG_POINTS: u16 = 0x814f;
const POINT_BYTES: usize = 8;
const READY: u8 = 0x80;

pub struct Goodix<B: I2c> {
    bus: B,
    address: u8,
    tracker: Tracker,
}

impl<B: I2c> Goodix<B> {
    pub fn new(bus: B, address: u8) -> Self {
        Goodix {
            bus,
            address,
            tracker: Tracker::new(),
        }
    }

    fn read(&mut self, reg: u16, into: &mut [u8]) -> Result<()> {
        self.bus.write_read(self.address, &reg.to_be_bytes(), into)
    }

    fn clear_status(&mut self) -> Result<()> {
        let [hi, lo] = REG_STATUS.to_be_bytes();
        self.bus.write(self.address, &[hi, lo, 0])
    }
}

impl<B: I2c> TouchController for Goodix<B> {
    fn probe(&mut self) -> Result<()> {
        let mut id = [0; 4];
        self.read(REG_PRODUCT_ID, &mut id)?;
        if id[0] == b'9' {
            Ok(())
        } else {
            Err(KernelError::NotFound)
        }
    }

    fn service(&mut self, queue: &mut InputQueue) -> Result<usize> {
        let mut status = [0];
        self.read(REG_STATUS, &mut status)?;
        if status[0] & READY == 0 {
            return Ok(0); // no new report
        }
        let count = (status[0] & 0x0f) as usize;
        if count > MAX_CONTACTS {
            self.clear_status()?;
            return Err(KernelError::Protocol);
        }
        let mut raw = [0u8; MAX_CONTACTS * POINT_BYTES];
        if count > 0 {
            self.read(REG_POINTS, &mut raw[..count * POINT_BYTES])?;
        }
        // Acknowledge before processing so the chip can prepare the next report.
        self.clear_status()?;
        let mut contacts = [Contact { id: 0, x: 0, y: 0 }; MAX_CONTACTS];
        for (c, p) in contacts
            .iter_mut()
            .zip(raw.chunks_exact(POINT_BYTES))
            .take(count)
        {
            *c = Contact {
                id: p[0] & 0x0f,
                x: u16::from_le_bytes([p[1], p[2]]),
                y: u16::from_le_bytes([p[3], p[4]]),
            };
        }
        Ok(self.tracker.update(&contacts[..count], queue))
    }
}
