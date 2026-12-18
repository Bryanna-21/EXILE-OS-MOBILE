# EXILE OS: how it is built

One page to find anything. Each part does one job and can be changed and
updated on its own.

## The pieces on the phone

| Piece | What it is | Where | Updated as |
|---|---|---|---|
| Boot | BootShim + lk1st (from the Windows boot menu), extlinux | `boot/`, `lk/` | site installer |
| Kernel | mainline msm8226 + Lumia patches (SMP, GPU, Wi-Fi) | `kernel/` | package `linux-postmarketos-qcom-msm8226` |
| Boot files keeper | puts the Lumia device tree and the kernel command line back after any update | `system/cheip-bootfix`, `system/cheip-cmdline` | in `cheip-shell` |
| Boot logo | Plymouth theme, held until the shell's first frame | `system/plymouth/cheip/` | in `cheip-shell` |
| Shell | everything on screen: home, system apps, compositor, store | `shell/` | package `cheip-shell` |
| System services | USB link, firmware, charging, helper for root actions | `system/` | in `cheip-shell` |
| Base | which packages make EXILE OS (WebKitGTK browser, Waydroid...) | `packaging/postmarketos-ui-cheip` | package `postmarketos-ui-cheip` |

## The shell (`shell/`)

Rust + Slint. The UI is in `shell/ui/*.slint`, the logic in `shell/src/`.

| Module | Job |
|---|---|
| `main.rs`, `controller.rs` | start, wiring, shared state, home and app windows |
| `ctl_*.rs` | one per system app: `ctl_settings`, `ctl_files`, `ctl_clock`, `ctl_comm` (phone, messages), `ctl_web`, `ctl_store`, `ctl_style` |
| `wl.rs` | Wayland compositor (smithay, own thread): outside apps, input, GPU buffers |
| `ctl_wl.rs` | outside apps in the shell: the browser (cheip-web), Linux apps, Android apps (Waydroid), textures, keyboard |
| `system.rs` | talks to the system: Wi-Fi, battery, brightness, Android, helper |
| `modem.rs`, `voice.rs` | ModemManager (calls, SMS, SIM, data, GPS) and the call audio path |
| `ctl_browser.rs`, `ctl_pick.rs` | the browser's tabs, downloads and text selection; the file picker shared by the browser and Linux apps (`system/portal`) |
| `update.rs` | update channels and manifest |
| `store.rs` | the user's data (notes, contacts, settings) in JSON |
| `vendor/` | patched Slint backend: Skia and FemtoVG straight to the MDP display pipe, frame stats |

Rendering: Skia (GPU) first, FemtoVG if Skia fails, CPU only after two
crashes in a row (`system/cheip-session`).

## Root actions

The shell runs as the user. Anything needing root goes through one
script, `system/cheip-helper` (update, channel, Android, power, time...),
allowed by `system/cheip.doas.conf` and nothing else.

## Updates

1. A change to `RELEASE` builds a release (`.github/workflows/release.yml`):
   the shell cross-compiled with Skia, the kernel, the packages, the image.
2. The site (`pages.yml`) publishes two channels:
   - `ota/test`: every new build, only for phones with Test updates on
     (Developer options);
   - `ota/stable`: the build named in `STABLE`, moved there after a try on
     a real phone.
3. On the phone `cheip-helper update` installs the EXILE OS packages, falls
   back to the full index when a new dependency is needed, checks nothing
   was left behind, then fixes the boot files. One restart.

## Building and checking on a PC

```sh
cd shell
cargo run                                   # the shell in a 360x640 window
cargo test --no-default-features --features screens --lib
CHEIP_PREVIEW=1 cargo run --no-default-features --features screens --bin cheip-screens -- /tmp/prev
cargo run --no-default-features --features device --bin wltest -- weston-terminal   # compositor
```

## Where the work stands

`docs/TODO.md`, in priority order.
