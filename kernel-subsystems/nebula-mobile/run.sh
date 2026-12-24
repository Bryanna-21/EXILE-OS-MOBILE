#!/usr/bin/env bash
# Boot in QEMU and fail unless the kernel self-test reports PASS.
# Usage: ./run.sh aarch64|armv7 [extra qemu args...]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
arch="${1:?usage: ./run.sh aarch64|armv7 [qemu args]}"; shift
case "$arch" in
  aarch64) q=(qemu-system-aarch64 -machine virt,gic-version=2 -cpu cortex-a53 -m 256M -kernel dist/aarch64/Image) ;;
  armv7)   q=(qemu-system-arm -machine virt,gic-version=2 -cpu cortex-a7 -m 256M -kernel dist/armv7/zImage) ;;
  *) echo "unknown arch $arch" >&2; exit 2 ;;
esac
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
log="$work/serial.log"
disk=()
# A fresh test disk holding the user program. Without it the loader checks are skipped.
if [[ -f dist/aarch64/init.elf ]] && ! ./tools/mkdisk.sh >/dev/null; then
  echo "warning: cannot make the test disk (install dosfstools and mtools)" >&2
fi
if [[ -f dist/disk.img ]]; then
  cp dist/disk.img "$work/disk.img" # each run starts from a fresh copy
  disk=(-global virtio-mmio.force-legacy=false -drive "file=$work/disk.img,format=raw,if=none,id=d0" -device virtio-blk-device,drive=d0)
fi
timeout 90 "${q[@]}" "${disk[@]}" -display none -monitor none -nic none -serial "file:$log" "$@" || { cat "$log"; echo "QEMU failed or timed out" >&2; exit 1; }
cat "$log"
grep -q "NEBULA-MOBILE SELFTEST: PASS" "$log"
# Check from outside what the kernel and its programs did to the disk.
if [[ ${#disk[@]} -gt 0 && $arch == aarch64 ]]; then
  export MTOOLS_SKIP_CHECK=1
  grep -q "ELF64 program loads" "$log"
  [[ "$(mcopy -i "$work/disk.img" ::OUT.TXT -)" == "written by user mode" ]] || { echo "OUT.TXT is wrong" >&2; exit 1; }
  "$(command -v fsck.fat || echo /usr/sbin/fsck.fat)" -n "$work/disk.img" >/dev/null || { echo "fsck.fat found damage" >&2; exit 1; }
  echo "disk verified from the host: OUT.TXT correct, fsck.fat clean"
fi
