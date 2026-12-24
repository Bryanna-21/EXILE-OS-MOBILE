//! FAT32 on a 512-byte-sector block device, whole-disk or first FAT32 MBR partition.
//!
//! * Names are 8.3 and case-insensitive. Long-name entries are ignored, so a long-named
//!   file is visible only under its short alias.
//! * No delete, rename or mkdir. Timestamps are not maintained.
//! * Not journalled: losing power during a write can leave lost clusters. Data is written
//!   before the metadata that refers to it.
//!
//! On-disk values are untrusted: every cluster number is range-checked and every chain
//! walk is bounded.

use super::vfs::{DirEntry, FileSystem, MAX_NAME, Node};
use crate::drivers::storage::{BlockDevice, SECTOR};
use crate::error::{KernelError, Result};

const END_OF_CHAIN: u32 = 0x0fff_ffff;
const EOC_MIN: u32 = 0x0fff_fff8;
const ENTRY_BYTES: usize = 32;
const PER_SECTOR: usize = SECTOR / ENTRY_BYTES;
const ATTR_VOLUME: u8 = 0x08;
const ATTR_DIRECTORY: u8 = 0x10;
const ATTR_READ_ONLY: u8 = 0x01;
const ATTR_ARCHIVE: u8 = 0x20;
const DELETED: u8 = 0xe5;
/// FAT limits a directory to 65536 entries.
const MAX_DIR_ENTRIES: u32 = 65536;

struct Geometry {
    fat_start: u64,
    fat_sectors: u64,
    fats: u64,
    /// `Some(n)`: mirroring is off and only FAT `n` is live.
    active_fat: Option<u64>,
    data_start: u64,
    sectors_per_cluster: u32,
    /// Valid clusters are `2..limit`.
    limit: u32,
    root: u32,
    info: u64,
}

pub struct Fat32<D: BlockDevice> {
    device: D,
    geo: Geometry,
    cache: [u8; SECTOR],
    cached: Option<u64>,
    /// Where the next free-cluster search starts.
    hint: u32,
    info_invalidated: bool,
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// "readme.txt" → "README  TXT", or `None` if it is not a legal short name.
pub fn short_name(name: &str) -> Option<[u8; 11]> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !e.is_empty() => (s, e),
        Some(_) => return None,
        None => (name, ""),
    };
    if stem.is_empty() || stem.len() > 8 || ext.len() > 3 {
        return None;
    }
    let mut out = [b' '; 11];
    for (part, at) in [(stem, 0), (ext, 8)] {
        for (i, c) in part.bytes().enumerate() {
            if !(c.is_ascii_alphanumeric() || b"!#$%&'()-@^_`{}~".contains(&c)) {
                return None;
            }
            out[at + i] = c.to_ascii_uppercase();
        }
    }
    Some(out)
}

fn display_name(raw: &[u8]) -> ([u8; MAX_NAME], u8) {
    let mut out = [0; MAX_NAME];
    let mut n = 0;
    let trimmed = |s: &[u8]| s.iter().rposition(|&c| c != b' ').map_or(0, |p| p + 1);
    let stem = &raw[..trimmed(&raw[..8])];
    let ext = &raw[8..8 + trimmed(&raw[8..11])];
    let dot: &[u8] = if ext.is_empty() { b"" } else { b"." };
    for &c in stem.iter().chain(dot).chain(ext) {
        out[n] = c;
        n += 1;
    }
    // 0x05 stands for a leading 0xE5.
    if out[0] == 0x05 {
        out[0] = DELETED;
    }
    (out, n as u8)
}

/// Position of a directory entry packed into `Node::entry`. Zero means "the root".
fn pack(sector: u64, index: usize) -> u64 {
    sector << 4 | index as u64
}

impl<D: BlockDevice> Fat32<D> {
    pub fn mount(mut device: D) -> Result<Self> {
        let mut s = [0; SECTOR];
        device.read(0, &mut s)?;
        if le16(&s, 510) != 0xaa55 {
            return Err(KernelError::BadFormat);
        }
        // A boot sector starts with a jump; otherwise look for a partition table.
        let mut start = 0u64;
        if !(s[0] == 0xeb || s[0] == 0xe9) {
            let part = (0..4)
                .map(|i| &s[446 + i * 16..462 + i * 16])
                .find(|p| matches!(p[4], 0x0b | 0x0c))
                .ok_or(KernelError::BadFormat)?;
            start = le32(part, 8) as u64;
            device.read(start, &mut s)?;
            if le16(&s, 510) != 0xaa55 {
                return Err(KernelError::BadFormat);
            }
        }
        let spc = s[13] as u32;
        let reserved = le16(&s, 14) as u64;
        let fats = s[16] as u64;
        // Small volumes keep the count in the 16-bit field.
        let total = match le16(&s, 19) {
            0 => le32(&s, 32) as u64,
            n => n as u64,
        };
        let fat_sectors = le32(&s, 36) as u64;
        let root = le32(&s, 44);
        if le16(&s, 11) as usize != SECTOR
            || !spc.is_power_of_two()
            || reserved == 0
            || !(1..=2).contains(&fats)
            || le16(&s, 17) != 0 // FAT12/16 have a fixed root directory
            || le16(&s, 22) != 0
            || fat_sectors == 0
        {
            return Err(KernelError::BadFormat);
        }
        let meta = reserved + fats * fat_sectors;
        if total <= meta || start + total > device.sector_count() {
            return Err(KernelError::Corrupt);
        }
        let clusters = (total - meta) / spc as u64;
        // The FAT must be able to describe every cluster.
        let limit = (clusters + 2)
            .min(fat_sectors * (SECTOR as u64 / 4))
            .min(EOC_MIN as u64 - 1) as u32;
        if root < 2 || root >= limit {
            return Err(KernelError::Corrupt);
        }
        let flags = le16(&s, 40);
        let active_fat = (flags & 0x80 != 0).then_some((flags & 0x0f) as u64);
        if active_fat.is_some_and(|n| n >= fats) {
            return Err(KernelError::Corrupt);
        }
        let info = le16(&s, 48) as u64;
        Ok(Fat32 {
            device,
            geo: Geometry {
                fat_start: start + reserved,
                fat_sectors,
                fats,
                active_fat,
                data_start: start + meta,
                sectors_per_cluster: spc,
                limit,
                root,
                info: if info != 0 && info < reserved {
                    start + info
                } else {
                    0
                },
            },
            cache: [0; SECTOR],
            cached: None,
            hint: 2,
            info_invalidated: false,
        })
    }

    fn load(&mut self, lba: u64) -> Result<()> {
        if self.cached != Some(lba) {
            self.cached = None;
            self.device.read(lba, &mut self.cache)?;
            self.cached = Some(lba);
        }
        Ok(())
    }

    /// Write the cached sector to `lba` (write-through).
    fn store(&mut self, lba: u64) -> Result<()> {
        self.cached = None;
        self.device.write(lba, &self.cache)?;
        self.cached = Some(lba);
        Ok(())
    }

    fn check(&self, cluster: u32) -> Result<u32> {
        if cluster >= 2 && cluster < self.geo.limit {
            Ok(cluster)
        } else {
            Err(KernelError::Corrupt)
        }
    }

    fn first_sector(&self, cluster: u32) -> Result<u64> {
        let c = self.check(cluster)?;
        Ok(self.geo.data_start + (c - 2) as u64 * self.geo.sectors_per_cluster as u64)
    }

    fn cluster_bytes(&self) -> u32 {
        self.geo.sectors_per_cluster * SECTOR as u32
    }

    fn fat_entry(&mut self, cluster: u32) -> Result<u32> {
        let c = self.check(cluster)? as u64;
        let first = self.geo.fat_start + self.geo.active_fat.unwrap_or(0) * self.geo.fat_sectors;
        self.load(first + c / 128)?;
        Ok(le32(&self.cache, (c % 128) as usize * 4) & END_OF_CHAIN)
    }

    fn set_fat_entry(&mut self, cluster: u32, value: u32) -> Result<()> {
        let c = self.check(cluster)? as u64;
        self.invalidate_info()?;
        let copies = match self.geo.active_fat {
            Some(n) => n..n + 1,
            None => 0..self.geo.fats,
        };
        for copy in copies {
            let lba = self.geo.fat_start + copy * self.geo.fat_sectors + c / 128;
            self.load(lba)?;
            let at = (c % 128) as usize * 4;
            // The top four bits are reserved and preserved.
            let new = le32(&self.cache, at) & !END_OF_CHAIN | value & END_OF_CHAIN;
            self.cache[at..at + 4].copy_from_slice(&new.to_le_bytes());
            self.store(lba)?;
        }
        Ok(())
    }

    /// The FSInfo free count is only a hint; mark it unknown instead of letting it lie.
    fn invalidate_info(&mut self) -> Result<()> {
        if self.info_invalidated || self.geo.info == 0 {
            return Ok(());
        }
        let lba = self.geo.info;
        self.load(lba)?;
        if le32(&self.cache, 0) == 0x4161_5252 && le32(&self.cache, 484) == 0x6141_7272 {
            self.cache[488..496].fill(0xff);
            self.store(lba)?;
        }
        self.info_invalidated = true;
        Ok(())
    }

    /// The cluster after `cluster`, or `None` at the end of its chain.
    fn next(&mut self, cluster: u32) -> Result<Option<u32>> {
        match self.fat_entry(cluster)? {
            v if v >= EOC_MIN => Ok(None),
            v => self.check(v).map(Some),
        }
    }

    /// Follow `steps` links from `start`.
    fn walk(&mut self, start: u32, steps: u32) -> Result<u32> {
        if steps >= self.geo.limit {
            return Err(KernelError::Corrupt);
        }
        let mut c = self.check(start)?;
        for _ in 0..steps {
            c = self.next(c)?.ok_or(KernelError::Corrupt)?;
        }
        Ok(c)
    }

    /// Claim a free cluster as a new chain end, optionally linked after `previous`.
    fn allocate(&mut self, previous: Option<u32>) -> Result<u32> {
        let span = self.geo.limit - 2;
        for i in 0..span {
            let c = 2 + (self.hint - 2 + i) % span;
            if self.fat_entry(c)? == 0 {
                self.set_fat_entry(c, END_OF_CHAIN)?;
                if let Some(p) = previous {
                    self.set_fat_entry(p, c)?;
                }
                self.hint = 2 + (c - 1) % span;
                return Ok(c);
            }
        }
        Err(KernelError::NoSpace)
    }

    fn free_chain(&mut self, start: u32) -> Result<()> {
        let mut c = Some(self.check(start)?);
        for _ in 0..self.geo.limit {
            let Some(current) = c else { return Ok(()) };
            c = self.next(current)?;
            self.set_fat_entry(current, 0)?;
        }
        Err(KernelError::Corrupt)
    }

    /// The sector holding directory slot `index`, if the chain reaches that far.
    fn dir_sector(&mut self, dir: u32, index: u32) -> Result<Option<u64>> {
        let per_cluster = self.geo.sectors_per_cluster * PER_SECTOR as u32;
        let mut c = self.check(dir)?;
        for _ in 0..index / per_cluster {
            match self.next(c)? {
                Some(n) => c = n,
                None => return Ok(None),
            }
        }
        let sector = (index % per_cluster) / PER_SECTOR as u32;
        Ok(Some(self.first_sector(c)? + sector as u64))
    }

    /// Find the next real entry from `*cursor`, returning it with its raw 11-byte name.
    fn scan(&mut self, dir: u32, cursor: &mut u32) -> Result<Option<([u8; 11], Node)>> {
        while *cursor < MAX_DIR_ENTRIES {
            let Some(lba) = self.dir_sector(dir, *cursor)? else {
                break;
            };
            self.load(lba)?;
            let index = *cursor as usize % PER_SECTOR;
            let e = &self.cache[index * ENTRY_BYTES..(index + 1) * ENTRY_BYTES];
            if e[0] == 0 {
                break;
            }
            *cursor += 1;
            // Long-name entries (attribute 0x0F) carry the volume bit too.
            if e[0] == DELETED || e[11] & ATTR_VOLUME != 0 {
                continue;
            }
            let mut name = [0; 11];
            name.copy_from_slice(&e[..11]);
            let node = Node {
                start: (le16(e, 20) as u32) << 16 | le16(e, 26) as u32,
                size: le32(e, 28),
                is_dir: e[11] & ATTR_DIRECTORY != 0,
                entry: pack(lba, index),
            };
            return Ok(Some((name, node)));
        }
        Ok(None)
    }

    fn find(&mut self, dir: u32, name: &[u8; 11]) -> Result<Node> {
        let mut cursor = 0;
        while let Some((raw, node)) = self.scan(dir, &mut cursor)? {
            if raw == *name {
                return Ok(node);
            }
        }
        Err(KernelError::NotFound)
    }

    fn root(&self) -> Node {
        Node {
            start: self.geo.root,
            size: 0,
            is_dir: true,
            entry: 0,
        }
    }

    /// Rewrite the first cluster and size in a file's directory entry.
    fn save_entry(&mut self, node: &Node) -> Result<()> {
        let (lba, index) = (node.entry >> 4, (node.entry & 15) as usize);
        self.load(lba)?;
        let at = index * ENTRY_BYTES;
        let e = &mut self.cache[at..at + ENTRY_BYTES];
        e[20..22].copy_from_slice(&((node.start >> 16) as u16).to_le_bytes());
        e[26..28].copy_from_slice(&(node.start as u16).to_le_bytes());
        e[28..32].copy_from_slice(&node.size.to_le_bytes());
        e[11] |= ATTR_ARCHIVE;
        self.store(lba)
    }

    fn check_writable(&mut self, node: &Node) -> Result<()> {
        if node.is_dir || node.entry == 0 {
            return Err(KernelError::IsDirectory);
        }
        self.load(node.entry >> 4)?;
        if self.cache[(node.entry & 15) as usize * ENTRY_BYTES + 11] & ATTR_READ_ONLY != 0 {
            return Err(KernelError::PermissionDenied);
        }
        Ok(())
    }

    /// An unused slot in `dir`, growing the directory by a zeroed cluster if needed.
    fn free_slot(&mut self, dir: u32) -> Result<(u64, usize)> {
        for index in 0..MAX_DIR_ENTRIES {
            let lba = match self.dir_sector(dir, index)? {
                Some(lba) => lba,
                None => {
                    let per_cluster = self.geo.sectors_per_cluster * PER_SECTOR as u32;
                    let last = self.walk(dir, index / per_cluster - 1)?;
                    let fresh = self.allocate(None)?;
                    let first = self.first_sector(fresh)?;
                    for s in 0..self.geo.sectors_per_cluster as u64 {
                        self.cache.fill(0);
                        self.store(first + s)?;
                    }
                    self.set_fat_entry(last, fresh)?;
                    first
                }
            };
            self.load(lba)?;
            let slot = index as usize % PER_SECTOR;
            if matches!(self.cache[slot * ENTRY_BYTES], 0 | DELETED) {
                return Ok((lba, slot));
            }
        }
        Err(KernelError::NoSpace)
    }
}

impl<D: BlockDevice> FileSystem for Fat32<D> {
    fn lookup(&mut self, path: &str) -> Result<Node> {
        let mut node = self.root();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !node.is_dir {
                return Err(KernelError::NotDirectory);
            }
            let name = short_name(part).ok_or(KernelError::NotFound)?;
            node = self.find(node.start, &name)?;
        }
        Ok(node)
    }

    fn create(&mut self, path: &str) -> Result<Node> {
        let (parent, name) = path.rsplit_once('/').ok_or(KernelError::InvalidArgument)?;
        let name = short_name(name).ok_or(KernelError::InvalidArgument)?;
        let dir = self.lookup(parent)?;
        if !dir.is_dir {
            return Err(KernelError::NotDirectory);
        }
        match self.find(dir.start, &name) {
            Ok(_) => return Err(KernelError::AlreadyExists),
            Err(KernelError::NotFound) => {}
            Err(e) => return Err(e),
        }
        let (lba, slot) = self.free_slot(dir.start)?;
        self.load(lba)?;
        let at = slot * ENTRY_BYTES;
        // A slot after the end marker must be followed by another marker.
        let was_end = self.cache[at] == 0;
        let e = &mut self.cache[at..at + ENTRY_BYTES];
        e.fill(0);
        e[..11].copy_from_slice(&name);
        e[11] = ATTR_ARCHIVE;
        // 1980-01-01, the earliest valid FAT date.
        for field in [16, 18, 24] {
            e[field] = 0x21;
        }
        if was_end && slot + 1 < PER_SECTOR {
            self.cache[at + ENTRY_BYTES] = 0;
        }
        self.store(lba)?;
        Ok(Node {
            start: 0,
            size: 0,
            is_dir: false,
            entry: pack(lba, slot),
        })
    }

    fn read(&mut self, node: &Node, offset: u32, buf: &mut [u8]) -> Result<usize> {
        if node.is_dir {
            return Err(KernelError::IsDirectory);
        }
        let want = buf.len().min(node.size.saturating_sub(offset) as usize);
        if want == 0 {
            return Ok(0);
        }
        let size = self.cluster_bytes();
        let mut cluster = self.walk(node.start, offset / size)?;
        let mut done = 0;
        while done < want {
            let at = offset + done as u32;
            if done > 0 && at.is_multiple_of(size) {
                cluster = self.next(cluster)?.ok_or(KernelError::Corrupt)?;
            }
            let lba = self.first_sector(cluster)? + ((at % size) / SECTOR as u32) as u64;
            let from = at as usize % SECTOR;
            let n = (SECTOR - from).min(want - done);
            self.load(lba)?;
            buf[done..done + n].copy_from_slice(&self.cache[from..from + n]);
            done += n;
        }
        Ok(done)
    }

    fn write(&mut self, node: &mut Node, offset: u32, data: &[u8]) -> Result<usize> {
        self.check_writable(node)?;
        if offset > node.size {
            return Err(KernelError::InvalidArgument);
        }
        let len = u32::try_from(data.len()).map_err(|_| KernelError::NoSpace)?;
        offset.checked_add(len).ok_or(KernelError::NoSpace)?;
        if data.is_empty() {
            return Ok(0);
        }
        let size = self.cluster_bytes();
        if node.start == 0 {
            node.start = self.allocate(None)?;
            self.save_entry(node)?;
        }
        // Reach the cluster holding `offset`, extending a chain that ends early.
        let mut cluster = self.check(node.start)?;
        for _ in 0..offset / size {
            cluster = match self.next(cluster)? {
                Some(n) => n,
                None => self.allocate(Some(cluster))?,
            };
        }
        let mut done = 0;
        while done < data.len() {
            let at = offset + done as u32;
            if done > 0 && at.is_multiple_of(size) {
                cluster = match self.next(cluster)? {
                    Some(n) => n,
                    None => match self.allocate(Some(cluster)) {
                        Ok(n) => n,
                        // Disk full: keep what was written.
                        Err(KernelError::NoSpace) => break,
                        Err(e) => return Err(e),
                    },
                };
            }
            let lba = self.first_sector(cluster)? + ((at % size) / SECTOR as u32) as u64;
            let from = at as usize % SECTOR;
            let n = (SECTOR - from).min(data.len() - done);
            if n == SECTOR {
                self.cached = None;
                self.cache.copy_from_slice(&data[done..done + n]);
            } else {
                self.load(lba)?;
                self.cache[from..from + n].copy_from_slice(&data[done..done + n]);
            }
            self.store(lba)?;
            done += n;
        }
        node.size = node.size.max(offset + done as u32);
        self.save_entry(node)?;
        Ok(done)
    }

    fn truncate(&mut self, node: &mut Node) -> Result<()> {
        self.check_writable(node)?;
        let old = core::mem::take(&mut node.start);
        node.size = 0;
        self.save_entry(node)?;
        if old != 0 {
            self.free_chain(old)?;
        }
        Ok(())
    }

    fn next_entry(&mut self, node: &Node, cursor: &mut u32) -> Result<Option<DirEntry>> {
        if !node.is_dir {
            return Err(KernelError::NotDirectory);
        }
        // ".." of a first-level directory stores cluster 0 for the root.
        let dir = if node.start == 0 {
            self.geo.root
        } else {
            node.start
        };
        while let Some((raw, node)) = self.scan(dir, cursor)? {
            if raw[0] == b'.' {
                continue;
            }
            let (name, name_len) = display_name(&raw);
            return Ok(Some(DirEntry {
                name,
                name_len,
                node,
            }));
        }
        Ok(None)
    }

    fn sync(&mut self) -> Result<()> {
        self.device.flush()
    }
}
