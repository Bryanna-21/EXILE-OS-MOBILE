//! Virtual filesystem: paths, open files and descriptors over one mounted filesystem.
//! No heap: the open-file table has a fixed size.
//!
//! A file open for writing is exclusive, so no descriptor ever holds stale metadata.

use crate::error::{KernelError, Result};

pub const O_RDONLY: u32 = 0;
pub const O_WRONLY: u32 = 1;
pub const O_RDWR: u32 = 2;
pub const O_CREAT: u32 = 0x40;
pub const O_TRUNC: u32 = 0x200;
pub const O_APPEND: u32 = 0x400;
const ACCESS: u32 = 3;

/// Descriptors below this are the console.
pub const FIRST_FD: usize = 3;
pub const MAX_OPEN: usize = 32;
pub const MAX_PATH: usize = 128;
/// Longest name a directory entry can carry ("NAMENAME.EXT").
pub const MAX_NAME: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node {
    /// Filesystem-specific position of the data (FAT: first cluster).
    pub start: u32,
    pub size: u32,
    pub is_dir: bool,
    /// Filesystem-specific position of the directory entry.
    pub entry: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirEntry {
    pub name: [u8; MAX_NAME],
    pub name_len: u8,
    pub node: Node,
}

impl DirEntry {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_len as usize]
    }
}

pub trait FileSystem {
    fn lookup(&mut self, path: &str) -> Result<Node>;
    /// Create an empty file; fails if it exists.
    fn create(&mut self, path: &str) -> Result<Node>;
    fn read(&mut self, node: &Node, offset: u32, buf: &mut [u8]) -> Result<usize>;
    /// Write at `offset <= node.size`, growing the file as needed. Updates `node`.
    fn write(&mut self, node: &mut Node, offset: u32, data: &[u8]) -> Result<usize>;
    fn truncate(&mut self, node: &mut Node) -> Result<()>;
    /// The entry at or after `*cursor` in directory `node`, advancing the cursor.
    fn next_entry(&mut self, node: &Node, cursor: &mut u32) -> Result<Option<DirEntry>>;
    fn sync(&mut self) -> Result<()>;
}

#[derive(Clone, Copy)]
struct OpenFile {
    owner: usize,
    node: Node,
    offset: u32,
    flags: u32,
}

pub struct Vfs<F: FileSystem> {
    fs: F,
    files: [Option<OpenFile>; MAX_OPEN],
}

impl<F: FileSystem> Vfs<F> {
    pub const fn new(fs: F) -> Self {
        Vfs {
            fs,
            files: [None; MAX_OPEN],
        }
    }

    pub fn filesystem(&mut self) -> &mut F {
        &mut self.fs
    }

    /// Open `path` (absolute) on behalf of `owner`; returns a descriptor.
    pub fn open(&mut self, owner: usize, path: &str, flags: u32) -> Result<usize> {
        if !path.starts_with('/')
            || path.len() > MAX_PATH
            || flags & !(ACCESS | O_CREAT | O_TRUNC | O_APPEND) != 0
            || flags & ACCESS == ACCESS
        {
            return Err(KernelError::InvalidArgument);
        }
        let writing = flags & ACCESS != O_RDONLY;
        if !writing && flags & (O_CREAT | O_TRUNC | O_APPEND) != 0 {
            return Err(KernelError::InvalidArgument);
        }
        let slot = self
            .files
            .iter()
            .position(Option::is_none)
            .ok_or(KernelError::TooManyOpen)?;
        let mut node = match self.fs.lookup(path) {
            Err(KernelError::NotFound) if flags & O_CREAT != 0 => self.fs.create(path)?,
            other => other?,
        };
        if node.is_dir && writing {
            return Err(KernelError::IsDirectory);
        }
        let clash = self
            .files
            .iter()
            .flatten()
            .any(|f| f.node.entry == node.entry && (writing || f.flags & ACCESS != O_RDONLY));
        if clash {
            return Err(KernelError::Busy);
        }
        if flags & O_TRUNC != 0 {
            self.fs.truncate(&mut node)?;
        }
        self.files[slot] = Some(OpenFile {
            owner,
            node,
            offset: 0,
            flags,
        });
        Ok(slot + FIRST_FD)
    }

    fn file(&mut self, owner: usize, fd: usize) -> Result<&mut OpenFile> {
        fd.checked_sub(FIRST_FD)
            .and_then(|i| self.files.get_mut(i))
            .and_then(Option::as_mut)
            .filter(|f| f.owner == owner)
            .ok_or(KernelError::BadDescriptor)
    }

    pub fn read(&mut self, owner: usize, fd: usize, buf: &mut [u8]) -> Result<usize> {
        let f = *self.file(owner, fd)?;
        if f.node.is_dir {
            return Err(KernelError::IsDirectory);
        }
        if f.flags & ACCESS == O_WRONLY {
            return Err(KernelError::BadDescriptor);
        }
        let n = self.fs.read(&f.node, f.offset, buf)?;
        self.file(owner, fd)?.offset += n as u32;
        Ok(n)
    }

    pub fn write(&mut self, owner: usize, fd: usize, data: &[u8]) -> Result<usize> {
        let mut f = *self.file(owner, fd)?;
        if f.flags & ACCESS == O_RDONLY {
            return Err(KernelError::BadDescriptor);
        }
        if f.flags & O_APPEND != 0 {
            f.offset = f.node.size;
        }
        let result = self.fs.write(&mut f.node, f.offset, data);
        if let Ok(n) = result {
            f.offset += n as u32;
        }
        // Keep the node even on failure: the filesystem may have extended it.
        *self.file(owner, fd)? = f;
        result
    }

    /// The next entry of an open directory, or `None` at the end.
    pub fn read_dir(&mut self, owner: usize, fd: usize) -> Result<Option<DirEntry>> {
        let mut f = *self.file(owner, fd)?;
        if !f.node.is_dir {
            return Err(KernelError::NotDirectory);
        }
        let entry = self.fs.next_entry(&f.node, &mut f.offset)?;
        *self.file(owner, fd)? = f;
        Ok(entry)
    }

    pub fn close(&mut self, owner: usize, fd: usize) -> Result<()> {
        let writing = self.file(owner, fd)?.flags & ACCESS != O_RDONLY;
        self.files[fd - FIRST_FD] = None;
        if writing { self.fs.sync() } else { Ok(()) }
    }

    /// Release everything `owner` left open, for example when a process dies.
    pub fn close_all(&mut self, owner: usize) -> Result<()> {
        let mut wrote = false;
        for slot in self.files.iter_mut() {
            if let Some(f) = slot
                && f.owner == owner
            {
                wrote |= f.flags & ACCESS != O_RDONLY;
                *slot = None;
            }
        }
        if wrote { self.fs.sync() } else { Ok(()) }
    }
}
