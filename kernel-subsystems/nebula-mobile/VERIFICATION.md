# Verification report, version 0.3.0 (23 December 2026)

Run with QEMU 8.2.2, rustc 1.97.0, dosfstools 4.2 and mtools 4.0.43. **Nothing was run on
a physical phone or against any real peripheral.**

| Check | Result | Log |
|---|---|---|
| Host tests | 56 of 56 pass | `logs/host-tests.log` |
| Self-test, AArch64, 4 CPUs, with disk | 46 of 46 pass; disk then checked by `fsck.fat` | `logs/boot-aarch64.log` |
| Self-test, ARMv7, with disk | 33 of 33 pass | `logs/boot-armv7.log` |
| Boot matrix: 16 configurations, 3 rounds | 48 of 48 pass | `logs/matrix.log` |
| QEMU with reserved memory, screen, no serial port | 5 of 5 pass | `logs/qemu-hardware.log` |
| Linux device trees for 4 phones: parser and memory planner | 4 of 4 pass | `logs/phone-trees.log` |
| `cargo check` (host and both targets), clippy `-D warnings`, rustfmt | clean | not logged |
| Board builds: Nexus 5, Lumia 735, Poco F1, OnePlus 6T | all build | not logged |
| Nexus 5 `boot.img` against EXILE-OS-MOBILE's `mkbootimg.py`, same ramdisk | byte-identical | not logged |

The target checks and builds used `-Zbuild-std` with the Rust 1.97.0 library sources.

## What the multi-core and loader checks show

A pinned thread ran on each CPU; counters shared under the spinlock and the mutex lost no
updates; two CPUs passed a token back and forth faster than timer preemption would allow.
A program read from a FAT32 disk ran in user mode, did file I/O, had bad pointers refused,
ran alongside a second copy at the same addresses without interference, and was killed for
writing kernel memory, writing its own code or overflowing its stack. Twenty load and exit
cycles leaked no memory.

QEMU emulates memory ordering and caches far more forgivingly than real cores. Passing
here does not show that barriers and cache maintenance are sufficient on a phone.

## Do the tests catch bugs?

Faults injected into a scratch copy, before the last small edit and the documentation:

| Injected fault | Result |
|---|---|
| Spinlock does not exclude | caught |
| Kernel lock never taken | caught |
| Stack overlaps the guard page | caught |
| Process pages not freed | caught |
| Read-only user pages treated as writable | caught |
| Second FAT copy not written | caught |

## Not verified

Any real phone. Touch, battery, SDHCI, SDIO, PCIe, modem and Wi-Fi code against real
devices: their tests use models written by the same author from the same understanding of
the registers, so a misreading would pass. Long-running stability. Any independent review.
