# Trying Nebula Mobile on a phone

**No build of this kernel has ever run on a physical phone.** Treat the first attempt as
an experiment. It may show nothing at all.

## Safety

- Use `fastboot boot`, which loads the kernel into RAM and writes nothing. **Do not
  `fastboot flash` it.** It is not an operating system and the phone would not be usable.
- An unlocked bootloader is required. **Unlocking erases the phone.** Use a spare.
- The kernel has no charging, thermal or power management. Do not leave it running.
- To get back, hold the power button until the phone restarts.

## Build the boot image

```sh
tools/phone_dtbs.sh                     # fetches Linux, compiles the device trees
tools/package.sh boards/poco-f1.env target/phone-dtbs/sdm845-xiaomi-beryllium-tianma.dtb
fastboot boot dist/aarch64-poco-f1/boot.img
```

| Board file | Device tree | Where output appears | Offsets |
|---|---|---|---|
| `poco-f1.env` | `sdm845-xiaomi-beryllium-tianma` | screen | unverified |
| `oneplus-6t.env` | `sdm845-oneplus-fajita` | screen, or serial | unverified |
| `lumia735.env` | `qcom-msm8926-microsoft-superman-lte` | screen, or serial | unverified |
| `nexus5.env` | `qcom-msm8974-lge-nexus5-hammerhead` | **serial only** | match postmarketOS |

- The Nexus 5 and Lumia 735 go through lk2nd (run `fastboot boot` against lk2nd), as in
  EXILE-OS-MOBILE's install notes for the Nexus 5.
- The Nexus 5 tree from Linux describes no screen. You need its serial console on the
  headphone jack (115200 baud, low-voltage adapter; check a wiring guide first).
- Poco F1 panels differ. The `ebbg` variant needs `sdm845-xiaomi-beryllium-ebbg` in
  `tools/phone_dtbs.sh` and in the board file.

## What is different in 0.3.0

- AArch64 boards now try to start the other cores with PSCI `CPU_ON` (up to 4 in total).
  This has only been done in QEMU. A core that does not answer is reported and left off; a
  core that faults while starting could hang the boot.
- No phone storage, touch, battery or radio is accessed. The self-test prints
  `[skip] program loader checks: no disk`.

## What success looks like

`Nebula Mobile 0.2.0`, the memory, timer and interrupt controller it found, then the
self-test and `NEBULA-MOBILE SELFTEST: PASS`. The phone then stays halted.

## If nothing appears

In rough order of likelihood:

1. The bootloader loaded the kernel somewhere other than `LOAD_ADDR`. The kernel then
   stops at once, on purpose.
2. The bootloader rejected the image or chose no device tree. Check `fastboot` output.
3. The screen is not being refreshed. Some panels (command mode) redraw only when told
   to, which this kernel does not do. Use serial.
4. The bootloader did not leave the serial port or display initialised. This kernel sets
   no clocks, baud rate or display timing.
5. The kernel faulted before it had a console. Until the device tree has been read it
   cannot print.

If some text appears, the last line shows how far boot got. A `[FAIL]` line is useful:
it names exactly what behaves differently from QEMU. On older Qualcomm cores the
`W^X controls` check may fail if the CPU lacks `WXN`.
