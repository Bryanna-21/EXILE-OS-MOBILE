//! Validation of user-supplied buffers. A buffer is accepted only if it lies entirely
//! inside one of the ranges the calling thread is allowed to read.

/// Longest transfer one syscall performs; longer requests are refused.
pub const MAX_IO: u64 = 4096;
const PAGE: u64 = 4096;

pub fn range_ok(ptr: u64, len: u64, allowed: &[(u64, u64)]) -> bool {
    if len == 0 || len > MAX_IO {
        return false;
    }
    match ptr.checked_add(len) {
        Some(end) => allowed.iter().any(|&(lo, hi)| ptr >= lo && end <= hi),
        None => false,
    }
}

/// Whether every page under `[ptr, ptr + len)` satisfies `page_ok` (given its address).
pub fn pages_ok(ptr: u64, len: u64, page_ok: impl Fn(u64) -> bool) -> bool {
    if len == 0 || len > MAX_IO {
        return false;
    }
    let Some(last) = ptr.checked_add(len - 1) else {
        return false;
    };
    (ptr / PAGE..=last / PAGE).all(|p| page_ok(p * PAGE))
}
