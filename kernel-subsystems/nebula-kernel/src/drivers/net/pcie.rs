//! PCIe configuration space through an ECAM window. Link training and the root complex
//! are SoC-specific and must already be up.

use crate::drivers::bus::RegisterIo;
use crate::error::{KernelError, Result};

const ID: usize = 0x00;
const COMMAND: usize = 0x04;
const CLASS: usize = 0x08;
const HEADER: usize = 0x0c;
const BAR0: usize = 0x10;
const MEMORY_SPACE: u32 = 1 << 1;
const BUS_MASTER: u32 = 1 << 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Function {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor: u16,
    pub product: u16,
    /// Base class in the top byte, then subclass.
    pub class: u16,
}

impl Function {
    fn config_offset(&self, register: usize) -> usize {
        ecam_offset(self.bus, self.device, self.function, register)
    }
}

pub fn ecam_offset(bus: u8, device: u8, function: u8, register: usize) -> usize {
    (bus as usize) << 20
        | (device as usize & 31) << 15
        | (function as usize & 7) << 12
        | (register & 0xffc)
}

fn probe(io: &mut impl RegisterIo, bus: u8, device: u8, function: u8) -> Option<Function> {
    let id = io.read32(ecam_offset(bus, device, function, ID));
    let vendor = id as u16;
    if vendor == 0xffff || vendor == 0 {
        return None;
    }
    let class = (io.read32(ecam_offset(bus, device, function, CLASS)) >> 16) as u16;
    Some(Function {
        bus,
        device,
        function,
        vendor,
        product: (id >> 16) as u16,
        class,
    })
}

/// List the functions on one bus into `out`; returns how many. Bridges are not followed.
pub fn enumerate(io: &mut impl RegisterIo, bus: u8, out: &mut [Function]) -> Result<usize> {
    let mut n = 0;
    for device in 0..32 {
        let Some(first) = probe(io, bus, device, 0) else {
            continue;
        };
        let header = io.read32(ecam_offset(bus, device, 0, HEADER)) >> 16;
        let functions = if header & 0x80 != 0 { 8 } else { 1 };
        for function in 0..functions {
            let found = if function == 0 {
                Some(first)
            } else {
                probe(io, bus, device, function)
            };
            if let Some(f) = found {
                *out.get_mut(n).ok_or(KernelError::NoSpace)? = f;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// Enable memory decoding and bus mastering; returns BAR0's memory address.
pub fn enable(io: &mut impl RegisterIo, f: &Function) -> Result<u64> {
    let bar = io.read32(f.config_offset(BAR0));
    if bar & 1 != 0 {
        return Err(KernelError::Unsupported); // an I/O-space BAR
    }
    let mut base = (bar & !0xf) as u64;
    if bar & 0x6 == 0x4 {
        base |= (io.read32(f.config_offset(BAR0 + 4)) as u64) << 32;
    }
    if base == 0 {
        return Err(KernelError::Unsupported); // firmware assigned no address
    }
    let command = io.read32(f.config_offset(COMMAND)) & 0xffff; // status bits are RW1C
    io.write32(
        f.config_offset(COMMAND),
        command | MEMORY_SPACE | BUS_MASTER,
    );
    Ok(base)
}
