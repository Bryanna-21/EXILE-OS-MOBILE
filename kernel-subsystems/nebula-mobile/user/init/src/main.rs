//! `init`: loaded from the disk by the kernel. The argument selects what it does; the
//! kernel self-test checks each exit status or fault.
#![no_std]
#![no_main]
// `&mut *(&raw mut STATIC)` is how a `static mut` is borrowed here.
#![allow(clippy::deref_addrof)]

mod sys;

use core::ptr::{read_volatile, write_volatile};
use sys::*;

const OUT: &[u8] = b"written by user mode\n";
static GREETING: &[u8] = b"  init: hello from an ELF64 program loaded from disk\n";
static mut INITIALISED: u64 = 0x1122_3344;
static mut ZEROED: [u8; 6000] = [0; 6000];
static mut MINE: u64 = 0;

/// Exit with `step` unless `ok`.
fn need(ok: bool, step: u64) {
    if !ok {
        exit(step);
    }
}

fn files() {
    need(write(1, GREETING) == GREETING.len() as i64, 1);
    // SAFETY: single-threaded process.
    unsafe {
        need(read_volatile(&raw const INITIALISED) == 0x1122_3344, 2);
        let z = &raw const ZEROED as *const u8;
        need((0..6000).all(|i| read_volatile(z.add(i)) == 0), 3);
    }

    let fd = open("/MOTD.TXT", O_RDONLY);
    need(fd >= 3, 4);
    let mut buf = [0; 128];
    let n = read(fd, &mut buf);
    need(n > 0, 5);
    write(1, &buf[..n as usize]);
    need(read(fd, &mut buf) == 0, 6);
    need(close(fd) == 0, 7);

    let fd = open("/OUT.TXT", O_WRONLY | O_CREAT | O_TRUNC);
    need(fd >= 3, 8);
    need(write(fd, OUT) == OUT.len() as i64, 9);
    need(close(fd) == 0, 10);
    let fd = open("/OUT.TXT", O_RDONLY);
    need(read(fd, &mut buf) == OUT.len() as i64, 11);
    need(&buf[..OUT.len()] == OUT, 12);
    need(close(fd) == 0, 13);

    // More than one kernel copy chunk, through a buffer that crosses pages.
    // SAFETY: single-threaded process.
    let big = unsafe { &mut *(&raw mut ZEROED) };
    for (i, b) in big.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    let fd = open("/BIG.BIN", O_WRONLY | O_CREAT | O_TRUNC);
    need(write(fd, &big[..4096]) == 4096, 14);
    need(write(fd, &big[4096..]) == 1904, 15);
    close(fd);
    big.fill(0);
    let fd = open("/BIG.BIN", O_RDONLY);
    need(read(fd, &mut big[..4096]) == 4096, 16);
    need(read(fd, &mut big[4096..]) == 1904, 17);
    need(
        big.iter().enumerate().all(|(i, &b)| b == (i % 251) as u8),
        18,
    );
    close(fd);

    let dir = open("/", O_RDONLY);
    need(dir >= 3, 19);
    let mut name = [0; 12];
    let mut found = false;
    loop {
        let n = read_dir(dir, &mut name);
        need(n >= 0, 20);
        if n == 0 {
            break;
        }
        found |= &name[..n as usize] == b"INIT.ELF";
    }
    need(found, 21);
    need(close(dir) == 0, 22);
}

fn refusals() {
    const ENOENT: i64 = -2;
    const EBADF: i64 = -9;
    const EFAULT: i64 = -14;
    need(open("/NOPE", O_RDONLY) == ENOENT, 30);
    // A kernel address, an unmapped address and the guard page.
    need(write_raw(1, 0x4008_0000, 16) == EFAULT, 31);
    need(write_raw(1, 0x40_0010_0000, 16) == EFAULT, 32);
    need(write_raw(1, 0x40_001f_b000, 16) == EFAULT, 33);
    need(write_raw(1, u64::MAX - 4, 16) == EFAULT, 34);
    // The kernel must not write into read-only pages on the program's behalf.
    let fd = open("/MOTD.TXT", O_RDONLY);
    need(read_raw(fd, GREETING.as_ptr() as u64, 4) == EFAULT, 35);
    need(read_raw(fd, files as *const () as u64, 4) == EFAULT, 36);
    close(fd);
    need(write(0, b"x") == EBADF, 37);
    need(write(77, b"x") == EBADF, 38);
    need(close(fd) == EBADF, 39);
    // An oversized request is shortened, not refused.
    let fd = open("/BIG.BIN", O_RDONLY);
    // SAFETY: single-threaded process.
    let big = unsafe { &mut *(&raw mut ZEROED) };
    need(read(fd, big) == 4096, 42);
    close(fd);
    let dir = open("/", O_RDONLY);
    need(read_dir(dir, &mut [0; 4]) == -22, 43);
    close(dir);
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.start")]
pub extern "C" fn _start(arg: u64) -> ! {
    match arg {
        0 => {
            files();
            refusals();
            write(1, b"  init: files and refusals ok\n");
        }
        // Two instances run at once at the same addresses with different values.
        1 | 2 => {
            // SAFETY: single-threaded process.
            unsafe { write_volatile(&raw mut MINE, arg * 1111) };
            for _ in 0..5 {
                sleep(2);
                yield_now();
                // SAFETY: as above.
                need(unsafe { read_volatile(&raw const MINE) } == arg * 1111, 40);
            }
        }
        // Each of these must kill the process.
        // SAFETY: deliberate faults.
        3 => unsafe { write_volatile(0x4008_0000 as *mut u64, 0) },
        4 => unsafe { write_volatile(_start as *const () as usize as *mut u32, 0) },
        5 => unsafe { write_volatile(0x40_001f_bff0 as *mut u64, 0) },
        6 => {
            // Exit while holding a file open for writing.
            need(open("/LEFT.TXT", O_WRONLY | O_CREAT) >= 3, 41);
        }
        _ => exit(99),
    }
    exit(0)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    exit(100)
}
