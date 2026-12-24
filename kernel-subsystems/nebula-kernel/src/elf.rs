//! ELF64 parsing and validation for static executables. Pure: the caller supplies the
//! bytes and does the loading. Input is untrusted.

use crate::error::{KernelError, Result};

pub const HEADER_BYTES: usize = 64;
pub const PHDR_BYTES: usize = 56;
pub const MAX_PHDRS: usize = 16;
pub const MACHINE_AARCH64: u16 = 183;
const PAGE: u64 = 4096;

const PT_NULL: u32 = 0;
const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PF_R: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub entry: u64,
    pub phoff: u64,
    pub phnum: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Segment {
    pub offset: u64,
    pub vaddr: u64,
    pub file_size: u64,
    pub mem_size: u64,
    pub write: bool,
    pub execute: bool,
}

impl Segment {
    /// First and one-past-last page numbers touched.
    pub fn pages(&self) -> (u64, u64) {
        (
            self.vaddr / PAGE,
            (self.vaddr + self.mem_size).div_ceil(PAGE),
        )
    }
}

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn u64le(b: &[u8], at: usize) -> u64 {
    u32le(b, at) as u64 | (u32le(b, at + 4) as u64) << 32
}

pub fn parse_header(b: &[u8; HEADER_BYTES], machine: u16) -> Result<Header> {
    if &b[..4] != b"\x7fELF" {
        return Err(KernelError::BadFormat);
    }
    // 64-bit, little-endian, version 1.
    if b[4] != 2 || b[5] != 1 || b[6] != 1 || u32le(b, 20) != 1 {
        return Err(KernelError::BadFormat);
    }
    // ET_EXEC only: there is no relocation support.
    if u16le(b, 16) != 2 || u16le(b, 18) != machine {
        return Err(KernelError::Unsupported);
    }
    let phnum = u16le(b, 56) as usize;
    if u16le(b, 54) as usize != PHDR_BYTES || phnum == 0 || phnum > MAX_PHDRS {
        return Err(KernelError::BadFormat);
    }
    Ok(Header {
        entry: u64le(b, 24),
        phoff: u64le(b, 32),
        phnum,
    })
}

/// `Ok(None)` for headers that need no action.
pub fn parse_phdr(b: &[u8; PHDR_BYTES]) -> Result<Option<Segment>> {
    match u32le(b, 0) {
        PT_LOAD => {}
        PT_DYNAMIC | PT_INTERP => return Err(KernelError::Unsupported),
        PT_NULL => return Ok(None),
        _ => return Ok(None),
    }
    let flags = u32le(b, 4);
    let s = Segment {
        offset: u64le(b, 8),
        vaddr: u64le(b, 16),
        file_size: u64le(b, 32),
        mem_size: u64le(b, 40),
        write: flags & PF_W != 0,
        execute: flags & PF_X != 0,
    };
    if s.mem_size == 0 {
        return Ok(None);
    }
    // Write-only is not expressible, and writable code is refused.
    if flags & PF_R == 0 || (s.write && s.execute) {
        return Err(KernelError::BadFormat);
    }
    Ok(Some(s))
}

/// Check the loadable segments as a set against the address window `[low, high)`.
pub fn validate(segments: &[Segment], entry: u64, low: u64, high: u64) -> Result<()> {
    if segments.is_empty() {
        return Err(KernelError::BadFormat);
    }
    for (i, s) in segments.iter().enumerate() {
        let end = s.vaddr.checked_add(s.mem_size);
        if s.file_size > s.mem_size
            || s.offset.checked_add(s.file_size).is_none()
            || s.vaddr % PAGE != s.offset % PAGE
        {
            return Err(KernelError::BadFormat);
        }
        if s.vaddr < low || end.is_none_or(|e| e > high) {
            return Err(KernelError::BadFormat);
        }
        // Two segments sharing a page would merge their permissions.
        let (a, b) = s.pages();
        if segments[..i].iter().any(|o| {
            let (c, d) = o.pages();
            a < d && c < b
        }) {
            return Err(KernelError::BadFormat);
        }
    }
    let runnable = segments
        .iter()
        .any(|s| s.execute && entry >= s.vaddr && entry - s.vaddr < s.mem_size);
    if !runnable || !entry.is_multiple_of(4) {
        return Err(KernelError::BadFormat);
    }
    Ok(())
}
