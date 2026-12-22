# Hardware Support Matrix & Multi-Arch Contract

Scope: Defines how EXILE-OS-MOBILE stays universal across CPU architectures and SoCs while keeping device-specific code isolated under `devices/<vendor>-<codename>/`.

## 1. Architecture Tiers
- **Tier 1 (Active Bring-up):** `aarch64` (SM4450 `xiaomi-sky`, mainline-close Linux), `x86_64` (UEFI / QEMU).
- **Tier 2 (Planned Compatibility):** `riscv64` (RVA23 baseline), `armv7` (legacy 32-bit ARM).

## 2. Universal Runtime Rules
- `system/` and `scripts/` must remain architecture-agnostic and read capabilities from `scripts/exile-hw-profile.sh` or standard kernel interfaces (`/proc`, `/sys`, `/dev/dri`, `/dev/binderfs`).
- Device-specific Device Trees, firmware blobs, and out-of-tree kernel patches stay strictly inside `devices/<vendor>-<codename>/`.
- Non-Linux host environments must report `host-native` rather than claiming Linux translation readiness.
- Missing optional capabilities (e.g., `binderfs`, `psi`, DRM acceleration) must degrade optional subsystems gracefully without crashing native OS services.
