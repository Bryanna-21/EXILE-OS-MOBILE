# Developing EXILE OS

## On a PC

```sh
cd shell
cargo run                                                  # the shell in a 360x640 window
cargo test --no-default-features --features screens --lib  # tests
cargo run --release --no-default-features --features screens --bin cheip-screens -- ../screens
CHEIP_PREVIEW=1 cargo run --no-default-features --features screens --bin cheip-screens -- /tmp/prev
cargo run --no-default-features --features device --bin wltest -- weston-terminal   # compositor
```

`cheip-screens` renders every screen to PNG without a display.

## Repository

```
shell/        the shell: Rust in src/, Slint UI in ui/
system/       services, root helper, boot fixes, browser (cheip-web), audio UCM
packaging/    APKBUILDs: cheip-shell, postmarketos-ui-cheip, Store apps
kernel/       kernel patches and config fragments (Lumia 735)
boot/ lk/     BootShim and the lk1st patch (Lumia boot chain)
scripts/      device tree additions, signing key, cross builds, Store catalog
devices/      one folder per device (see docs/PORTING.md)
site/         website and web installer (GitHub Pages)
web-demo/     the shell compiled to WebAssembly for the live demo
```

How the pieces fit: [ARCHITECTURE.md](ARCHITECTURE.md).

## Releases

1. Write the new version in `RELEASE` and its notes in `CHANGELOG.md`, push.
2. `Release EXILE OS` builds the kernel, the packages, the image and the
   signed repository (about 30 minutes).
3. Pages publishes it on the **test** channel.
4. After a try on a real phone, the version goes in `STABLE`: the stable
   channel and the web installer move to it.

Channels, signing and forks: [OTA.md](OTA.md).

## First setup of a fork

1. `scripts/gen-key.sh`, then `gh secret set CHEIP_APK_KEY < cheip-os.rsa`
   and commit `keys/cheip-os.rsa.pub`. Never commit the private key.
2. Point `DEFAULT_MANIFEST` in `shell/src/update.rs` and the repository in
   `packaging/postmarketos-ui-cheip/postmarketos-ui-cheip.post-install` at
   your own Pages URL.
3. Turn on GitHub Pages with GitHub Actions as the source.

## Licenses

Code GPL-3.0-or-later. Google Sans Flex under the SIL Open Font License 1.1.
Fluent UI System Icons (Microsoft) under MIT. Dynamic colours with
material-color-utilities (crate `material-colors`, Apache 2.0).
