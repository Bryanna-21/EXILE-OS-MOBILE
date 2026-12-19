# Component Provenance Register

Status: Baseline (Phase 0 — Bring-up & Prototyping Host)
Rule: No external component may be represented as an original implementation.

| Component | Path / Package | Classification | Upstream Origin | License | Replacement Strategy |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Base Userspace | `postmarketos-base` | External dependency | postmarketOS / Alpine Linux | GPL-2.0 / Mixed | Replace with independent system services & init in later phase |
| Target Kernel | `linux-postmarketos-qcom-sm4450` (6.18 patches) | Modified / External dependency | Linux mainline + postmarketOS | GPL-2.0 | Deferred until Kernel-Readiness Gate is approved |
| Device Packaging | `devices/xiaomi-sky/` | Modified | cheip-os / postmarketOS snapshot | MIT / GPL-2.0 | Retain as reference HAL / bring-up target |
| Android Compatibility | `waydroid` (optional) | External dependency | Waydroid / LineageOS | GPL-3.0 | Isolate as optional compatibility subsystem |
| Linux Sandboxing | `flatpak` (optional) | External dependency | Flatpak / Flathub | LGPL-2.1 | Optional until native package format is finalized |
| Windows Compatibility | `box64` + `wine` (optional) | External dependency | Box64 / Wine | MIT / LGPL-2.1 | Best-effort optional layer only |
| Universal Setup Script | `scripts/exile-universal-setup.sh` | Original | EXILE-OS-MOBILE | TBD | Evolve into declarative runtime manager |
| Governance Docs | `docs/governance/` | Original | EXILE-OS-MOBILE | TBD | Canonical source of project contracts |
