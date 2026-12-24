//! Kernel console: whatever the device tree offered, a serial port, a screen, or both.
use nebula_core::fbcon::{FbCon, Pixels};
use nebula_core::fdt::{Platform, UartKind};
use nebula_core::uart::{self, Mmio};

static mut UART: Option<(UartKind, usize)> = None;
static mut SCREEN: Option<(FbCon, usize)> = None;

struct Regs(usize);
impl Mmio for Regs {
    fn read(&mut self, offset: usize) -> u32 {
        // SAFETY: a register of the UART the device tree described.
        unsafe { core::ptr::read_volatile((self.0 + offset) as *const u32) }
    }
    fn write(&mut self, offset: usize, value: u32) {
        // SAFETY: as above.
        unsafe { core::ptr::write_volatile((self.0 + offset) as *mut u32, value) }
    }
}

struct Screen(usize);
impl Pixels for Screen {
    fn store(&mut self, offset: u64, value: u32, bytes: u32) {
        let at = self.0 + offset as usize;
        // SAFETY: FbCon only produces offsets inside width/height/stride, which the parser
        // checked against the framebuffer's size.
        unsafe {
            match bytes {
                4 => core::ptr::write_volatile(at as *mut u32, value),
                2 => core::ptr::write_volatile(at as *mut u16, value as u16),
                _ => {
                    for i in 0..bytes as usize {
                        core::ptr::write_volatile((at + i) as *mut u8, (value >> (8 * i)) as u8);
                    }
                }
            }
        }
    }
}

pub fn init(p: &Platform, addr_limit: u64) {
    // SAFETY: single-threaded boot.
    unsafe {
        UART = p
            .uart
            .filter(|u| u.1 < addr_limit)
            .map(|(k, b)| (k, b as usize));
        SCREEN =
            p.fb.filter(|f| f.base + f.size <= addr_limit)
                .and_then(|f| FbCon::new(f).map(|c| (c, f.base as usize)));
        if let Some((con, base)) = (*(&raw mut SCREEN)).as_mut() {
            con.clear(&mut Screen(*base));
        }
    }
}

pub fn has_screen() -> bool {
    // SAFETY: set once during boot.
    unsafe { (*(&raw const SCREEN)).is_some() }
}

/// Callers mask IRQs, which on one CPU serialises output.
pub fn put(byte: u8) {
    // SAFETY: single CPU, IRQs masked by the caller.
    unsafe {
        if let Some((kind, base)) = UART {
            if byte == b'\n' {
                uart::put(kind, &mut Regs(base), b'\r');
            }
            uart::put(kind, &mut Regs(base), byte);
        }
        if let Some((con, base)) = (*(&raw mut SCREEN)).as_mut() {
            con.put(&mut Screen(*base), byte);
        }
    }
}

pub struct Writer;
impl core::fmt::Write for Writer {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        s.bytes().for_each(put);
        Ok(())
    }
}
