//! Text console on a bootloader-provided linear framebuffer. Never reads the screen:
//! when the last row is full it wraps to the top.
use crate::fdt::{Framebuffer, PixelFormat};
use crate::font::FONT;

pub trait Pixels {
    /// Store the low `bytes` bytes (2, 3 or 4) of `value` at `offset` from the base.
    fn store(&mut self, offset: u64, value: u32, bytes: u32);
}

#[derive(Debug, Clone, Copy)]
pub struct FbCon {
    fb: Framebuffer,
    scale: u32,
    cols: u32,
    rows: u32,
    col: u32,
    row: u32,
}

impl FbCon {
    /// `None` if the screen cannot hold a single character.
    pub fn new(fb: Framebuffer) -> Option<FbCon> {
        let scale = (fb.width / 480).max(1);
        let (cols, rows) = (fb.width / (8 * scale), fb.height / (8 * scale));
        (cols > 0 && rows > 0).then_some(FbCon {
            fb,
            scale,
            cols,
            rows,
            col: 0,
            row: 0,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.cols, self.rows)
    }

    fn pixel(&self, out: &mut impl Pixels, x: u32, y: u32, on: bool) {
        let bytes = self.fb.format.bytes();
        let white = match self.fb.format {
            PixelFormat::Rgb565 => 0xffff,
            PixelFormat::Rgb888 => 0x00ff_ffff,
            PixelFormat::Xrgb8888 => 0xffff_ffff,
        };
        let offset = y as u64 * self.fb.stride as u64 + x as u64 * bytes as u64;
        out.store(offset, if on { white } else { 0 }, bytes);
    }

    fn cell(&self, out: &mut impl Pixels, col: u32, ch: u8) {
        let glyph = FONT[(ch & 0x7f) as usize];
        let side = 8 * self.scale;
        for dy in 0..side {
            for dx in 0..side {
                let on = glyph[(dy / self.scale) as usize] >> (dx / self.scale) & 1 != 0;
                self.pixel(out, col * side + dx, self.row * side + dy, on);
            }
        }
    }

    fn clear_row(&self, out: &mut impl Pixels) {
        for col in 0..self.cols {
            self.cell(out, col, b' ');
        }
    }

    fn newline(&mut self, out: &mut impl Pixels) {
        self.col = 0;
        self.row = (self.row + 1) % self.rows;
        self.clear_row(out);
    }

    pub fn clear(&mut self, out: &mut impl Pixels) {
        for row in 0..self.rows {
            self.row = row;
            self.clear_row(out);
        }
        (self.row, self.col) = (0, 0);
    }

    pub fn put(&mut self, out: &mut impl Pixels, byte: u8) {
        match byte {
            b'\n' => self.newline(out),
            b'\r' => self.col = 0,
            _ => {
                if self.col == self.cols {
                    self.newline(out);
                }
                self.cell(out, self.col, byte);
                self.col += 1;
            }
        }
    }
}
