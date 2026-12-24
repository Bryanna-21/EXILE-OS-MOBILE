//! VirtIO block device over MMIO (the non-legacy, version 2 interface), polled, one
//! sector per request through a bounce buffer.
//!
//! Buffers are given to the device by address, so the memory must be identity-mapped and
//! the device cache-coherent. Both hold on QEMU `virt`.

use super::{BlockDevice, SECTOR, check_range};
use crate::drivers::bus::RegisterIo;
use crate::error::{KernelError, Result};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

const MAGIC: usize = 0x000;
const VERSION: usize = 0x004;
const DEVICE_ID: usize = 0x008;
const DEVICE_FEATURES: usize = 0x010;
const DEVICE_FEATURES_SEL: usize = 0x014;
const DRIVER_FEATURES: usize = 0x020;
const DRIVER_FEATURES_SEL: usize = 0x024;
const QUEUE_SEL: usize = 0x030;
const QUEUE_NUM_MAX: usize = 0x034;
const QUEUE_NUM: usize = 0x038;
const QUEUE_READY: usize = 0x044;
const QUEUE_NOTIFY: usize = 0x050;
const INTERRUPT_STATUS: usize = 0x060;
const INTERRUPT_ACK: usize = 0x064;
const STATUS: usize = 0x070;
const QUEUE_DESC: usize = 0x080;
const QUEUE_DRIVER: usize = 0x090;
const QUEUE_DEVICE: usize = 0x0a0;
const CONFIG_CAPACITY: usize = 0x100;

const ACKNOWLEDGE: u32 = 1;
const DRIVER: u32 = 2;
const DRIVER_OK: u32 = 4;
const FEATURES_OK: u32 = 8;
const FAILED: u32 = 128;

const F_RO: u32 = 1 << 5;
const F_FLUSH: u32 = 1 << 9;
/// Feature bit 32, in the second feature word.
const F_VERSION_1: u32 = 1;

const T_IN: u32 = 0;
const T_OUT: u32 = 1;
const T_FLUSH: u32 = 4;

const NEXT: u16 = 1;
const DEVICE_WRITES: u16 = 2;
pub const QUEUE_SIZE: usize = 8;
const SPINS: u32 = 100_000_000;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Desc {
    pub addr: u64,
    pub len: u32,
    pub flags: u16,
    pub next: u16,
}

#[repr(C)]
pub struct Avail {
    pub flags: u16,
    pub idx: u16,
    pub ring: [u16; QUEUE_SIZE],
}

#[repr(C)]
pub struct Used {
    pub flags: u16,
    pub idx: u16,
    pub ring: [[u32; 2]; QUEUE_SIZE],
}

#[repr(C)]
pub struct Header {
    pub kind: u32,
    pub reserved: u32,
    pub sector: u64,
}

/// All memory shared with the device.
#[repr(C, align(4096))]
pub struct QueueMemory {
    pub desc: [Desc; QUEUE_SIZE],
    pub avail: Avail,
    pub used: Used,
    pub header: Header,
    pub status: u8,
    pub data: [u8; SECTOR],
}

impl QueueMemory {
    pub const ZERO: QueueMemory = QueueMemory {
        desc: [Desc {
            addr: 0,
            len: 0,
            flags: 0,
            next: 0,
        }; QUEUE_SIZE],
        avail: Avail {
            flags: 0,
            idx: 0,
            ring: [0; QUEUE_SIZE],
        },
        used: Used {
            flags: 0,
            idx: 0,
            ring: [[0; 2]; QUEUE_SIZE],
        },
        header: Header {
            kind: 0,
            reserved: 0,
            sector: 0,
        },
        status: 0,
        data: [0; SECTOR],
    };
}

pub struct VirtioBlk<R: RegisterIo> {
    regs: R,
    mem: *mut QueueMemory,
    sectors: u64,
    read_only: bool,
    can_flush: bool,
    /// Set when the device stopped answering: it may still own the buffers.
    dead: bool,
}

// SAFETY: the raw pointer refers to a `'static` buffer this driver owns exclusively.
unsafe impl<R: RegisterIo + Send> Send for VirtioBlk<R> {}

impl<R: RegisterIo> VirtioBlk<R> {
    /// Returns `NotFound` if `regs` is an empty slot or a different kind of device.
    pub fn new(mut regs: R, mem: &'static mut QueueMemory) -> Result<Self> {
        if regs.read32(MAGIC) != 0x7472_6976 || regs.read32(DEVICE_ID) != 2 {
            return Err(KernelError::NotFound);
        }
        if regs.read32(VERSION) != 2 {
            return Err(KernelError::Unsupported); // legacy interface
        }
        regs.write32(STATUS, 0);
        regs.write32(STATUS, ACKNOWLEDGE);
        regs.write32(STATUS, ACKNOWLEDGE | DRIVER);
        regs.write32(DEVICE_FEATURES_SEL, 0);
        let low = regs.read32(DEVICE_FEATURES);
        regs.write32(DEVICE_FEATURES_SEL, 1);
        let high = regs.read32(DEVICE_FEATURES);
        if high & F_VERSION_1 == 0 {
            regs.write32(STATUS, FAILED);
            return Err(KernelError::Unsupported);
        }
        regs.write32(DRIVER_FEATURES_SEL, 0);
        regs.write32(DRIVER_FEATURES, low & (F_RO | F_FLUSH));
        regs.write32(DRIVER_FEATURES_SEL, 1);
        regs.write32(DRIVER_FEATURES, F_VERSION_1);
        regs.write32(STATUS, ACKNOWLEDGE | DRIVER | FEATURES_OK);
        if regs.read32(STATUS) & FEATURES_OK == 0 {
            regs.write32(STATUS, FAILED);
            return Err(KernelError::Unsupported);
        }
        regs.write32(QUEUE_SEL, 0);
        if (regs.read32(QUEUE_NUM_MAX) as usize) < QUEUE_SIZE {
            regs.write32(STATUS, FAILED);
            return Err(KernelError::Unsupported);
        }
        regs.write32(QUEUE_NUM, QUEUE_SIZE as u32);
        let mem: *mut QueueMemory = mem;
        // SAFETY: `mem` is valid and not yet known to the device.
        let parts = unsafe {
            mem.write_bytes(0, 1);
            [
                (QUEUE_DESC, addr_of!((*mem).desc) as u64),
                (QUEUE_DRIVER, addr_of!((*mem).avail) as u64),
                (QUEUE_DEVICE, addr_of!((*mem).used) as u64),
            ]
        };
        for (reg, addr) in parts {
            regs.write32(reg, addr as u32);
            regs.write32(reg + 4, (addr >> 32) as u32);
        }
        regs.write32(QUEUE_READY, 1);
        regs.write32(STATUS, ACKNOWLEDGE | DRIVER | FEATURES_OK | DRIVER_OK);
        let sectors =
            regs.read32(CONFIG_CAPACITY) as u64 | (regs.read32(CONFIG_CAPACITY + 4) as u64) << 32;
        Ok(VirtioBlk {
            regs,
            mem,
            sectors,
            read_only: low & F_RO != 0,
            can_flush: low & F_FLUSH != 0,
            dead: false,
        })
    }

    /// Submit header, optional data buffer and status byte, then wait.
    fn request(&mut self, kind: u32, sector: u64, data: bool) -> Result<()> {
        if self.dead {
            return Err(KernelError::Io);
        }
        let m = self.mem;
        // SAFETY: `m` points at our queue memory; the device is idle between requests, and
        // every access it can race with is volatile and fenced.
        unsafe {
            write_volatile(
                addr_of_mut!((*m).header),
                Header {
                    kind,
                    reserved: 0,
                    sector,
                },
            );
            write_volatile(addr_of_mut!((*m).status), 0xff);
            let desc = addr_of_mut!((*m).desc) as *mut Desc;
            let status = Desc {
                addr: addr_of!((*m).status) as u64,
                len: 1,
                flags: DEVICE_WRITES,
                next: 0,
            };
            write_volatile(
                desc,
                Desc {
                    addr: addr_of!((*m).header) as u64,
                    len: size_of::<Header>() as u32,
                    flags: NEXT,
                    next: 1,
                },
            );
            if data {
                let flags = if kind == T_IN { DEVICE_WRITES } else { 0 };
                write_volatile(
                    desc.add(1),
                    Desc {
                        addr: addr_of!((*m).data) as u64,
                        len: SECTOR as u32,
                        flags: flags | NEXT,
                        next: 2,
                    },
                );
                write_volatile(desc.add(2), status);
            } else {
                write_volatile(desc.add(1), status);
            }
            let idx = read_volatile(addr_of!((*m).avail.idx));
            let ring = addr_of_mut!((*m).avail.ring) as *mut u16;
            write_volatile(ring.add(idx as usize % QUEUE_SIZE), 0);
            fence(Ordering::SeqCst);
            write_volatile(addr_of_mut!((*m).avail.idx), idx.wrapping_add(1));
            fence(Ordering::SeqCst);
            self.regs.write32(QUEUE_NOTIFY, 0);
            let done = (0..SPINS).any(|_| {
                fence(Ordering::SeqCst);
                let finished = read_volatile(addr_of!((*m).used.idx)) == idx.wrapping_add(1);
                core::hint::spin_loop();
                finished
            });
            if !done {
                self.dead = true;
                return Err(KernelError::Timeout);
            }
            let pending = self.regs.read32(INTERRUPT_STATUS);
            self.regs.write32(INTERRUPT_ACK, pending);
            match read_volatile(addr_of!((*m).status)) {
                0 => Ok(()),
                2 => Err(KernelError::Unsupported),
                _ => Err(KernelError::Io),
            }
        }
    }
}

impl<R: RegisterIo> BlockDevice for VirtioBlk<R> {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<()> {
        check_range(self.sectors, lba, buf.len())?;
        for (i, sector) in buf.chunks_exact_mut(SECTOR).enumerate() {
            self.request(T_IN, lba + i as u64, true)?;
            // SAFETY: the request has completed, so the device no longer writes `data`.
            let data = unsafe { read_volatile(addr_of!((*self.mem).data)) };
            sector.copy_from_slice(&data);
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<()> {
        check_range(self.sectors, lba, buf.len())?;
        if self.read_only {
            return Err(KernelError::PermissionDenied);
        }
        for (i, sector) in buf.chunks_exact(SECTOR).enumerate() {
            let mut data = [0; SECTOR];
            data.copy_from_slice(sector);
            // SAFETY: the device is idle between requests.
            unsafe { write_volatile(addr_of_mut!((*self.mem).data), data) };
            self.request(T_OUT, lba + i as u64, true)?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if self.can_flush {
            self.request(T_FLUSH, 0, false)
        } else {
            Ok(())
        }
    }
}
