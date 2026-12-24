#!/usr/bin/env bash
# Build the kernel for a board and wrap it, with that board's device tree, in boot.img.
# Usage: tools/package.sh boards/<name>.env path/to/<board>.dtb
# tools/phone_dtbs.sh leaves the device trees in target/phone-dtbs/ (use the .dtb, not the
# .filled.dtb: the phone's bootloader fills in the memory size itself).
set -euo pipefail
[[ $# == 2 ]] || { echo "usage: $0 boards/<name>.env <board.dtb>" >&2; exit 2; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
board="$(realpath "$1")" dtb="$(realpath "$2")"
[[ "$(od -An -tx1 -N4 "$dtb" | tr -d ' ')" == d00dfeed ]] || { echo "$dtb is not a device tree" >&2; exit 1; }
# shellcheck source=/dev/null
source "$board"
name="$(basename "$board" .env)"
BOARD="$board" "$root/build.sh"
out="$root/dist/$ARCH-$name"
if [[ $ARCH == aarch64 ]]; then
  gzip -9nc "$out/Image" > "$out/kernel-dtb"
else
  cp "$out/zImage" "$out/kernel-dtb"
fi
cat "$dtb" >> "$out/kernel-dtb"
python3 "$root/tools/mkbootimg.py" --kernel "$out/kernel-dtb" --base "$BASE" \
  --kernel_offset "$KERNEL_OFFSET" --ramdisk_offset "$RAMDISK_OFFSET" \
  --tags_offset "$TAGS_OFFSET" --pagesize "$PAGESIZE" --cmdline "" -o "$out/boot.img"
echo "built $out/boot.img"
echo "Try it from RAM first, which writes nothing to the phone:  fastboot boot $out/boot.img"
