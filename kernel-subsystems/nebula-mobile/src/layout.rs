//! Physical memory plan derived from the device tree: what may be mapped as normal RAM,
//! what must stay unmapped, and what the frame allocator may hand out. Pure.
use crate::fdt::Platform;

const GIB: u64 = 1 << 30;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Mapping {
    Ram,
    Device,
    Unmapped,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum LayoutError {
    ImageOutsideRam,
    ImageReserved,
}

#[derive(Debug, Clone, Copy)]
pub struct Layout<'a> {
    platform: &'a Platform,
    /// Managed RAM: the part of the image's bank inside the image's 1 GiB window.
    pub ram_start: u64,
    pub ram_end: u64,
    /// Size of the mapping block (2 MiB on AArch64, 1 MiB on ARMv7).
    pub block: u64,
    image: (u64, u64),
}

fn overlaps(a: u64, alen: u64, b: u64, blen: u64) -> bool {
    a < b.saturating_add(blen) && b < a.saturating_add(alen)
}

impl<'a> Layout<'a> {
    /// `limit` is the first address the MMU setup cannot reach (4 GiB on ARMv7).
    pub fn new(
        platform: &'a Platform,
        image: (u64, u64),
        block: u64,
        limit: u64,
    ) -> Result<Self, LayoutError> {
        let (start, end) = image;
        let window = start & !(GIB - 1);
        let bank = platform
            .banks()
            .iter()
            .find(|b| start >= b.base && end <= b.base.saturating_add(b.size))
            .ok_or(LayoutError::ImageOutsideRam)?;
        let ram_start = bank.base.max(window);
        let ram_end = bank
            .base
            .saturating_add(bank.size)
            .min(window + GIB)
            .min(limit);
        // The image must live in one mapping block, the one mapped page by page.
        if end > ram_end || start / block != (end - 1) / block {
            return Err(LayoutError::ImageOutsideRam);
        }
        let l = Layout {
            platform,
            ram_start,
            ram_end,
            block,
            image,
        };
        let clash = platform
            .reserved()
            .iter()
            .any(|r| r.no_map && overlaps(start, end - start, r.base, r.size))
            || platform
                .fb
                .is_some_and(|f| overlaps(start, end - start, f.base, f.size));
        if clash {
            return Err(LayoutError::ImageReserved);
        }
        Ok(l)
    }

    /// How the naturally aligned region `pa..pa+len` must be mapped.
    pub fn map(&self, pa: u64, len: u64) -> Mapping {
        if let Some(f) = self.platform.fb
            && overlaps(pa, len, f.base, f.size)
        {
            return Mapping::Device;
        }
        let no_map = self
            .platform
            .reserved()
            .iter()
            .any(|r| r.no_map && overlaps(pa, len, r.base, r.size));
        if no_map {
            Mapping::Unmapped
        } else if pa >= self.ram_start && pa + len <= self.ram_end {
            Mapping::Ram
        } else if overlaps(pa, len, self.ram_start, self.ram_end - self.ram_start) {
            Mapping::Unmapped // straddles the edge of RAM
        } else {
            Mapping::Device
        }
    }

    /// True if `pa` falls in the block that holds the image (mapped with 4 KiB pages).
    pub fn in_image_block(&self, pa: u64) -> bool {
        pa / self.block == self.image.0 / self.block
    }

    /// Call `reserve(addr, len)` for every range the frame allocator must not hand out.
    pub fn for_each_unusable(&self, mut reserve: impl FnMut(u64, u64)) {
        let mut pa = self.ram_start & !(self.block - 1);
        while pa < self.ram_end {
            if self.in_image_block(pa) {
                for page in (pa..pa + self.block).step_by(4096) {
                    if self.map(page, 4096) != Mapping::Ram {
                        reserve(page, 4096);
                    }
                }
            } else if self.map(pa, self.block) != Mapping::Ram {
                reserve(pa, self.block);
            }
            pa += self.block;
        }
        for r in self.platform.reserved() {
            reserve(r.base, r.size);
        }
    }
}
