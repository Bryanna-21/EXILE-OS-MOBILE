# Lenovo Yoga Tab 3 (`lenovo-lxf-p5100`)

MSM8909 (Snapdragon 210) tablet, 1 GB RAM, Adreno 304, 1280×800 landscape.
Port scope covers both variants (shared DT in the msm8916-mainline tree):

- **YT3-850F** — 8" WiFi (pmOS codename `lenovo-lxf-p5000`)
- **YT3-X50F** — 10" LTE (pmOS codename `lenovo-lxf-p5100`)

## Install

The tablet runs EXILE OS **from a microSD card** — the Android bootloader
chainloads [`lk2nd`](https://github.com/msm8916-mainline/lk2nd) via
fastboot, and lk2nd then boots EXILE OS from the SD. The eMMC (and
whatever OS is on it) is never touched; remove the card to go back.

Install steps are in [`install.json`](install.json). The short form:

1. Write the EXILE OS image onto a microSD (16 GB or more).
2. Reboot the tablet into fastboot (Power + Volume Down from off).
3. `fastboot boot lk2nd-msm8909.img` — RAM-boot only, nothing is written.

Needs an unlocked bootloader (Lenovo ships retail units unlocked) and
`fastboot` on the computer.

## What's here

- [`device.json`](device.json) — metadata.
- [`build.sh`](build.sh) — builds `lk2nd-msm8909.img` from upstream
  `msm8916-mainline/lk2nd` + `lk/cheip-sd.patch`. The release matrix
  calls this.
- [`install.json`](install.json) — the install flow for the web installer.
- `kernel/*.patch` — nine patches on the pmaports
  `linux-postmarketos-qcom-msm8916` aport, carried over from the upstream
  Nura port at <https://github.com/android-a5y7lte/yt3-850f-nura>:
  - `0001` GCC audio clocks (LPASS adapted from msm8916)
  - `0002` DTSI: audio + battery wiring for lxf-p5100
  - `0003` Camera-module power control
  - `0004` AW8736 speaker amp wiring
  - `0005` BMC150 IIO no-IRQ guard (rotation)
  - `0006` ELAN EPL2102 ambient-light driver
  - `0007` Adreno 304 catalog entry (render-only; Nura proved this works)
  - `0008` Headless msm_drm IOMMU: no VRAM carveout
  - `0009` CPU OPP + a7pll_opp_table: adds 1363.2 MHz (experimental OC)
- `kernel/config-additions` — CONFIG_SND_SOC_* for LPASS/WCD, battery
  (bq27500), charger (SMB347 via SMB358), BMC150, EPL2102, DRM_MSM.
- `ucm/*.conf` — ALSA UCM for the WCD codec + AW8736 speaker amp pair.

## What is already working on this device under mainline

Verified under Nura edge (postmarketOS + Phosh, same mainline kernel this
port uses):

- 1280×800 display via DSI (BOE NT35523)
- HiDeep touchscreen
- QCA9377 Wi-Fi + Bluetooth (ath10k_sdio)
- SMB358 charger + BQ27500 fuel gauge
- Adreno 304 GPU (freedreno, confirmed `glxinfo` returns `FD305`)
- BMC150 accelerometer (rotation)
- EPL2102 ambient light sensor
- USB gadget networking
- Speaker audio through AW8736 → WCD

Not working / not tested under either Nura or this port:

- Modem (device has no modem — Wi-Fi-only SKU)
- Camera (power control present, sensor stack not probed)
- Deep sleep (never validated)
- Hardware video decode (Venus block exists in the SoC; not wired in
  mainline yet — see upstream msm8939 Venus work as reference)
