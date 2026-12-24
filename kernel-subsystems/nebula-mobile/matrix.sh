#!/usr/bin/env bash
# Acceptance matrix in QEMU. Every case must reach SELFTEST: PASS with no [FAIL] line.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
REPEAT="${REPEAT:-3}"
pass=0; fail=0
if [[ -f dist/aarch64/init.elf ]]; then ./tools/mkdisk.sh >/dev/null || exit 1; fi
one() { # arch cpu mem smp machine-extra
  local q img log
  if [[ $1 == aarch64 ]]; then q=qemu-system-aarch64; img=dist/aarch64/Image; else q=qemu-system-arm; img=dist/armv7/zImage; fi
  log="$(mktemp)"
  local disk=() img2
  img2="$(mktemp)"
  if [[ -f dist/disk.img ]]; then
    cp dist/disk.img "$img2"
    disk=(-global virtio-mmio.force-legacy=false -drive "file=$img2,format=raw,if=none,id=d0" -device virtio-blk-device,drive=d0)
  fi
  local machine="virt,gic-version=2$5"
  [[ $5 == *gic-version=3* ]] && machine="virt$5"
  timeout 90 "$q" -machine "$machine" -cpu "$2" -m "$3" -smp "$4" -display none \
    -monitor none -nic none -serial "file:$log" -kernel "$img" "${disk[@]}" >/dev/null 2>&1
  local rc=$?
  local summary; summary="$(grep -a -- '-- done' "$log" | tr -d '\r')"
  if [[ $rc == 0 ]] && grep -aq "SELFTEST: PASS" "$log" && ! grep -aqE "\[FAIL\]|FATAL|PANIC" "$log"; then
    pass=$((pass+1)); printf 'PASS %-8s %-11s mem=%-5s smp=%s %-22s %s\n' "$1" "$2" "$3" "$4" "${5:-}" "$summary"
  else
    fail=$((fail+1)); printf 'FAIL %-8s %-11s mem=%-5s smp=%s %s rc=%s\n' "$1" "$2" "$3" "$4" "${5:-}" "$rc"; tail -15 "$log"
  fi
  rm -f "$log" "$img2"
}
for r in $(seq "$REPEAT"); do
  echo "== round $r"
  for cpu in cortex-a53 cortex-a57 cortex-a72; do one aarch64 $cpu 256M 1 ""; done
  one aarch64 cortex-a53 64M 1 ""
  one aarch64 cortex-a53 1G 4 ""
  one aarch64 cortex-a53 2G 8 ""
  one aarch64 cortex-a53 256M 4 ",virtualization=on"
  one aarch64 cortex-a57 256M 1 ",gic-version=3"
  one aarch64 cortex-a72 1G 8 ",gic-version=3"
  one aarch64 cortex-a53 256M 4 ",gic-version=3,virtualization=on"
  for cpu in cortex-a7 cortex-a15; do one armv7 $cpu 256M 1 ""; done
  one armv7 cortex-a7 64M 1 ""
  one armv7 cortex-a7 1G 4 ""
  one armv7 cortex-a7 2G 4 ""
  one armv7 cortex-a15 256M 4 ",virtualization=on"
done
echo "matrix: $pass passed, $fail failed"
[[ $fail == 0 ]]
