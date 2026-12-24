//! FocalTech FT5x06 / FT6x36 family.

use super::{Contact, InputQueue, TouchController, Tracker};
use crate::drivers::bus::I2c;
use crate::error::{KernelError, Result};

pub const ADDRESS: u8 = 0x38;
const REG_TD_STATUS: u8 = 0x02;
const REG_FIRST_POINT: u8 = 0x03;
const REG_VENDOR_ID: u8 = 0xa8;
const POINT_BYTES: usize = 6;
const MAX_POINTS: usize = 5;
const EVENT_LIFT: u8 = 1;

pub struct FocalTech<B: I2c> {
    bus: B,
    tracker: Tracker,
}

impl<B: I2c> FocalTech<B> {
    pub fn new(bus: B) -> Self {
        FocalTech {
            bus,
            tracker: Tracker::new(),
        }
    }
}

impl<B: I2c> TouchController for FocalTech<B> {
    fn probe(&mut self) -> Result<()> {
        let mut id = [0];
        self.bus.write_read(ADDRESS, &[REG_VENDOR_ID], &mut id)?;
        // A floating bus reads all ones or zeros.
        if id[0] == 0 || id[0] == 0xff {
            Err(KernelError::NotFound)
        } else {
            Ok(())
        }
    }

    fn service(&mut self, queue: &mut InputQueue) -> Result<usize> {
        let mut status = [0];
        self.bus
            .write_read(ADDRESS, &[REG_TD_STATUS], &mut status)?;
        let count = (status[0] & 0x0f) as usize;
        if count > MAX_POINTS {
            return Err(KernelError::Protocol);
        }
        let mut raw = [0u8; MAX_POINTS * POINT_BYTES];
        if count > 0 {
            self.bus
                .write_read(ADDRESS, &[REG_FIRST_POINT], &mut raw[..count * POINT_BYTES])?;
        }
        let mut contacts = [Contact { id: 0, x: 0, y: 0 }; MAX_POINTS];
        let mut n = 0;
        for p in raw.chunks_exact(POINT_BYTES).take(count) {
            if p[0] >> 6 == EVENT_LIFT {
                continue; // absent from the list, so the tracker reports Up
            }
            contacts[n] = Contact {
                id: p[2] >> 4,
                x: u16::from_be_bytes([p[0] & 0x0f, p[1]]),
                y: u16::from_be_bytes([p[2] & 0x0f, p[3]]),
            };
            n += 1;
        }
        Ok(self.tracker.update(&contacts[..n], queue))
    }
}
