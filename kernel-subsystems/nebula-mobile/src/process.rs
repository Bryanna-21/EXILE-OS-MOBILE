//! Loading ELF64 programs from the disk into their own address space, and taking them
//! apart again. AArch64 only.
//!
//! Each process sees a 2 MiB window at [`arch::USER_BASE`]:
//! program segments from the bottom, then an unmapped guard page, then its stack.

use crate::arch;
use crate::disk::{self, Disk};
use crate::kernel;
use nebula_core::elf::{self, Segment};
use nebula_core::error::{KernelError, Result};
use nebula_core::frame::PAGE;
use nebula_core::fs::vfs::{FileSystem, Node};

pub const STACK_PAGES: u64 = 4;
const WINDOW_END: u64 = arch::USER_BASE + arch::USER_WINDOW;
const STACK_LOW: u64 = WINDOW_END - STACK_PAGES * PAGE;
/// Segments must end below the guard page.
const IMAGE_END: u64 = STACK_LOW - PAGE;

struct Image {
    entry: u64,
    segments: [Segment; elf::MAX_PHDRS],
    count: usize,
}

fn read_exact(disk: &mut Disk, node: &Node, offset: u64, buf: &mut [u8]) -> Result<()> {
    let offset = u32::try_from(offset).map_err(|_| KernelError::BadFormat)?;
    if disk.filesystem().read(node, offset, buf)? != buf.len() {
        return Err(KernelError::BadFormat); // truncated file
    }
    Ok(())
}

/// Read and validate everything before any memory is committed.
fn parse(disk: &mut Disk, node: &Node) -> Result<Image> {
    let mut head = [0; elf::HEADER_BYTES];
    read_exact(disk, node, 0, &mut head)?;
    let header = elf::parse_header(&head, elf::MACHINE_AARCH64)?;
    let mut image = Image {
        entry: header.entry,
        segments: [Segment::default(); elf::MAX_PHDRS],
        count: 0,
    };
    for i in 0..header.phnum {
        let mut raw = [0; elf::PHDR_BYTES];
        let at = header
            .phoff
            .checked_add((i * elf::PHDR_BYTES) as u64)
            .ok_or(KernelError::BadFormat)?;
        read_exact(disk, node, at, &mut raw)?;
        if let Some(s) = elf::parse_phdr(&raw)? {
            image.segments[image.count] = s;
            image.count += 1;
        }
    }
    let segments = &image.segments[..image.count];
    elf::validate(segments, image.entry, arch::USER_BASE, IMAGE_END)?;
    if segments
        .iter()
        .any(|s| s.offset + s.file_size > node.size as u64)
    {
        return Err(KernelError::BadFormat);
    }
    Ok(image)
}

/// Allocate a zeroed frame and map it at `va` in `slot`. On failure nothing leaks.
fn new_page(slot: usize, va: u64, write: bool, execute: bool) -> Result<u64> {
    let pa = kernel::with_frames(|f| f.alloc()).ok_or(KernelError::NoMemory)?;
    // SAFETY: a freshly allocated, identity-mapped frame.
    unsafe { core::ptr::write_bytes(pa as usize as *mut u8, 0, PAGE as usize) };
    if let Err(e) = arch::user_map(slot, va, pa, write, execute) {
        kernel::free_frame(pa);
        return Err(e);
    }
    Ok(pa)
}

fn populate(disk: &mut Disk, node: &Node, image: &Image, slot: usize) -> Result<()> {
    for s in &image.segments[..image.count] {
        let (first, end) = s.pages();
        for page in first..end {
            let va = page * PAGE;
            let pa = new_page(slot, va, s.write, s.execute)?;
            // The part of this page that comes from the file.
            let lo = va.max(s.vaddr);
            let hi = (va + PAGE).min(s.vaddr + s.file_size);
            if lo < hi {
                // SAFETY: the frame is ours alone and `lo..hi` lies within this page.
                let into = unsafe {
                    core::slice::from_raw_parts_mut(
                        (pa + (lo - va)) as usize as *mut u8,
                        (hi - lo) as usize,
                    )
                };
                read_exact(disk, node, s.offset + (lo - s.vaddr), into)?;
            }
            if s.execute {
                arch::sync_instruction_memory(pa);
            }
        }
    }
    for i in 0..STACK_PAGES {
        new_page(slot, STACK_LOW + i * PAGE, true, false)?;
    }
    Ok(())
}

/// Start the program at `path` with `arg` in its first register. Returns its thread id.
///
/// The disk is read with the kernel lock held, which stalls the other CPUs for the
/// duration; acceptable for small programs.
pub fn spawn_elf(path: &str, arg: usize, prio: u8) -> Result<usize> {
    if !cfg!(target_arch = "aarch64") {
        return Err(KernelError::Unsupported);
    }
    disk::with(|disk| {
        let node = disk.filesystem().lookup(path)?;
        let image = parse(disk, &node)?;
        // The thread cannot run before the lock is released, so it is safe to fill its
        // address space afterwards.
        let id = kernel::spawn_process(image.entry, arg, prio, WINDOW_END)
            .ok_or(KernelError::NoMemory)?;
        if let Err(e) = populate(disk, &node, &image, id) {
            kernel::abandon(id);
            release(id);
            return Err(e);
        }
        arch::publish_tables();
        Ok(id)
    })
}

/// Return a process's pages to the allocator. Harmless for threads that have none.
pub fn release(slot: usize) {
    arch::user_unmap_all(slot, kernel::free_frame);
}
