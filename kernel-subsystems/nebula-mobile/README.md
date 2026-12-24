# Nebula Mobile 0.3.0

A small, self-contained kernel in Rust for **AArch64** and **ARMv7-A**, with no
third-party crates. It boots in QEMU's `virt` machine and tests itself on every boot.

**It has not been run on a physical phone.** It also cannot replace the Linux kernel in
EXILE-OS-MOBILE: the shell, apps and Waydroid there need Linux.

## Status of each subsystem

"Verified in QEMU" means run by the kernel on an emulated machine. "Model only" means
tested on the PC against software that imitates the device; expect to debug these on real
hardware.

| Subsystem | What is there | Verification |
|---|---|---|
| Boot, MMU, interrupts, timer, scheduler | Device-tree driven, GICv2/v3, preemptive priorities | Verified in QEMU |
| SMP | PSCI `CPU_ON`, up to 4 CPUs, per-CPU stacks, ticket spinlock, yielding mutex | Verified in QEMU, **AArch64 only** |
| Programs | ELF64 loader, per-process address space, guard page, EL0, syscalls | Verified in QEMU, **AArch64 only** |
| VFS and FAT32 | open, read, write, close, directory listing | Verified in QEMU and against `mkfs.fat`, `mtools`, `fsck.fat` |
| Disk: virtio-blk | Polled, one sector at a time | Verified in QEMU |
| Disk: SDHCI (eMMC) | PIO single-block read and write | Model only; never attached automatically |
| Disk: UFS | **Not written** | |
| Touch: Goodix, FocalTech | Report decoding, down/move/up events, ring buffer | Model only |
| Battery: MAX17048 | Percentage, voltage, charging state (read only) | Model only |
| Wi-Fi | SDIO CMD52/53, PCIe config space, interface trait | Model only; **cannot scan or connect** |
| Modem | AT command handling, QMI framing | Model only; **no calls, SMS or data** |

The touch, battery, SDHCI, Wi-Fi and modem code is a library with no connection to any
SoC. To use it on a phone, someone must implement `drivers::bus::I2c`,
`drivers::net::sdio::SdioHost`, `drivers::net::SerialPort` or provide the register block,
plus clocks, power, pin setup and interrupt routing for that SoC. None of those exist
here, so on a phone today there is no touch input, storage, battery reading or radio.

## Build, run, test

Needs Rust 1.85 or newer (tested with 1.97.0) with `rust-src`, `llvm-objcopy`, QEMU
(`qemu-system-aarch64`, `qemu-system-arm`; tested with 8.2.2), and for the disk tests
`dosfstools` and `mtools`.

```sh
rustup component add rust-src
./build.sh              # kernels, plus dist/aarch64/init.elf
cargo check             # host check of the portable library
cargo test              # host tests
./run.sh aarch64 -smp 4 # boot with a fresh test disk; fails unless the self-test passes
./run.sh armv7
./matrix.sh             # several CPUs, RAM sizes, core counts, GIC versions, EL2 entry
tools/qemu_hw_test.py   # screen, reserved memory, no serial port (needs dtc)
tools/phone_dtbs.sh     # real phone device trees from Linux (needs git, cpp, dtc)
```

`build.sh` builds the standard library from source (`-Zbuild-std`, with
`RUSTC_BOOTSTRAP=1` on a stable compiler), which may download its dependencies from
crates.io. After `rustup target add aarch64-unknown-none-softfloat`, plain
`cargo build --release --target aarch64-unknown-none-softfloat` should also work; that
route was not tried here.

Prebuilt QEMU images are in `prebuilt/` (checksums in `SHA256SUMS`). If the scripts are
not executable after unzipping, run `chmod +x *.sh tools/*.sh tools/*.py`.

## Layout

```
src/kernel.rs                      boot, threads, traps, syscalls, locking
src/smp.rs  process.rs  disk.rs    core bring-up, ELF loading, mounted disk
src/arch/                          all assembly, system registers and page tables in use
src/drivers/                       bus traits; storage/ touch/ power/ net/
src/fs/                            vfs.rs, fat32.rs
src/{sync,percpu,sched,error,elf}.rs
src/{fdt,layout,frame,pt,pt32,uaccess,uart,fbcon}.rs
src/{console,gic}.rs               serial, screen and interrupt controller glue
src/selftest.rs                    on-boot self-test
user/init/                         the program loaded from disk
boards/, tools/, tests/
```

SoC-specific addresses come from the device tree. Register access sits in `src/arch/`,
`src/drivers/`, `src/gic.rs` and `src/console.rs`.

## Syscall ABI (`svc #0`)

| Number | Call | Arguments | Returns |
|---|---|---|---|
| 1 | yield | | |
| 2 | sleep | ticks | |
| 3 | exit | code | does not return |
| 4 | ticks | | ticks since boot |
| 5 | write | fd, pointer, length | bytes written |
| 6 | open | path pointer, path length, flags | descriptor |
| 7 | read | fd, pointer, length | bytes read, 0 at end |
| 8 | close | fd | 0 |
| 9 | readdir | fd, pointer, length (at least 12) | name length, 0 at end |

Number in `x8` (AArch64) or `r7` (ARMv7); arguments from `x0` / `r0`. Failures are negated
Linux errno values. Transfers are shortened to 4096 bytes per call. Descriptor 0 is an
empty input; 1 and 2 are the console. Flags: read 0, write 1, read-write 2, create 0x40,
truncate 0x200, append 0x400.

## Limits

- **Never run on real hardware.**
- **The bootloader must have set up** the serial port and display. There is no clock, pin,
  power, watchdog or thermal control.
- **ARMv7 is single-core and has no program loader.** It does have the VFS, FAT32 and
  file syscalls (only the built-in test programs can call them).
- **SMP:** one run queue and one big kernel lock. No inter-processor interrupts, so an
  idle core notices new work at its next 10 ms tick. Disk access holds the lock, with
  interrupts off, so it stalls every core.
- **Programs:** static AArch64 ELF64 executables within a 2 MiB window, 16 KiB stack, no
  arguments beyond one integer. No `fork`, `exec`, signals, IPC or heap syscall.
- **FAT32:** 8.3 names only; no delete, rename, mkdir or timestamps; not journalled, so
  power loss while writing can lose data. A file open for writing is exclusive. No file
  permissions: any program can read or write any file.
- Only 1 GiB of the image's RAM bank is used. At most 12 threads besides the idle threads.
- **Hardening not done:** no kernel stack guard pages, KASLR, ASIDs or speculative
  execution mitigations. On ARMv7 the kernel is not blocked from executing user code.
- No independent security review. The tests were written by the same author as the code.
