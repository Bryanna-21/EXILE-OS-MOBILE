//! The system call interface: number in x8, arguments in x0..x2, result in x0.
//! Failures are negated errno values.

use core::arch::asm;

const EXIT: u64 = 3;
const YIELD: u64 = 1;
const SLEEP: u64 = 2;
const WRITE: u64 = 5;
const OPEN: u64 = 6;
const READ: u64 = 7;
const CLOSE: u64 = 8;
const READDIR: u64 = 9;

pub const O_RDONLY: u64 = 0;
pub const O_WRONLY: u64 = 1;
pub const O_CREAT: u64 = 0x40;
pub const O_TRUNC: u64 = 0x200;

fn call(n: u64, a: u64, b: u64, c: u64) -> i64 {
    let r: i64;
    // SAFETY: SVC enters the kernel, which validates every pointer and restores all
    // registers but x0.
    unsafe {
        asm!("svc #0", in("x8") n, inlateout("x0") a => r, in("x1") b, in("x2") c,
             options(nostack));
    }
    r
}

pub fn exit(code: u64) -> ! {
    loop {
        call(EXIT, code, 0, 0);
    }
}
pub fn yield_now() {
    call(YIELD, 0, 0, 0);
}
pub fn sleep(ticks: u64) {
    call(SLEEP, ticks, 0, 0);
}
pub fn write(fd: i64, bytes: &[u8]) -> i64 {
    call(WRITE, fd as u64, bytes.as_ptr() as u64, bytes.len() as u64)
}
/// Pass a raw address, to check that the kernel refuses bad ones.
pub fn write_raw(fd: i64, address: u64, len: u64) -> i64 {
    call(WRITE, fd as u64, address, len)
}
pub fn read(fd: i64, into: &mut [u8]) -> i64 {
    call(READ, fd as u64, into.as_mut_ptr() as u64, into.len() as u64)
}
pub fn read_raw(fd: i64, address: u64, len: u64) -> i64 {
    call(READ, fd as u64, address, len)
}
pub fn open(path: &str, flags: u64) -> i64 {
    call(OPEN, path.as_ptr() as u64, path.len() as u64, flags)
}
pub fn close(fd: i64) -> i64 {
    call(CLOSE, fd as u64, 0, 0)
}
pub fn read_dir(fd: i64, name: &mut [u8]) -> i64 {
    call(
        READDIR,
        fd as u64,
        name.as_mut_ptr() as u64,
        name.len() as u64,
    )
}
