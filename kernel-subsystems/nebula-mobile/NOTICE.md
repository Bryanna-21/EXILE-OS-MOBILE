# Provenance

Nebula Mobile is a new, self-contained kernel written for EXILE-OS-MOBILE, under Apache-2.0.

Its starting point was the small AArch64 entry stub in EXILE-OS
(`Nebula-Kernel/Source/EUK/src/arch/aarch64/`, Apache-2.0): the EL2 to EL1 drop and the
PL011 console follow that design. The rest was written fresh. It is **not** a port of the
EUK or OMNI subsystems in EXILE-OS (capabilities, IPC, Guardian, native services and so on
are not included).

`src/font.rs` is generated from `font8x8_basic.h` by Daniel Hepper
(https://github.com/dhepper/font8x8), released into the public domain.

Serial register offsets and sequences are hardware facts taken from Linux
(`msm_serial.c`, `qcom_geni_serial.c`, `geni-se.h`); no Linux code is included. Phone
device trees are not included: `tools/phone_dtbs.sh` fetches them from Linux.

The drivers in `src/drivers/` and `src/fs/fat32.rs` follow public interface descriptions
(VirtIO, the SD Host Controller and SDIO specifications, PCI Express ECAM, Microsoft's
FAT32 description, Goodix GT9xx, FocalTech FT5x06 and MAX17048 register layouts, 3GPP AT
commands and Qualcomm QMUX framing), written from memory rather than checked against the
documents. No third-party driver code is included.
