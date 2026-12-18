#!/bin/sh
# Build the bootloader for the Lenovo Yoga Tab 3 (YT3-850F / YT3-X50F,
# MSM8909). Called by the release device matrix.
#
# Inputs:
#   CHEIP_OUT          directory to write artifacts into. Defaults to
#                      <repo root>/boot-msm8909/ when unset.
#   TOOLCHAIN_PREFIX   ARM toolchain prefix. Defaults to arm-none-eabi-.
#
# Expects gcc-arm-none-eabi, device-tree-compiler and git on PATH.
#
# Output:
#   $CHEIP_OUT/lk2nd-msm8909.img — second-stage bootloader for the YT3.
#
# Notes:
#   - Upstream msm8916-mainline/lk2nd already carries the msm8909 project
#     target; no out-of-tree fork needed.
#   - lk/cheip-sd.patch applies cleanly (verified with patch --dry-run);
#     the fastboot-first auto-boot behaviour is generic to lk2nd, no
#     msm8226-specific code in the hunks.
set -eu

DEVICE_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$DEVICE_DIR/../.." && pwd)"
CHEIP_OUT="${CHEIP_OUT:-$REPO_ROOT/boot-msm8909}"
TOOLCHAIN_PREFIX="${TOOLCHAIN_PREFIX:-arm-none-eabi-}"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

git clone --depth 1 https://github.com/msm8916-mainline/lk2nd "$WORK/lk2nd"
cd "$WORK/lk2nd"
git apply "$REPO_ROOT/lk/cheip-sd.patch"

make TOOLCHAIN_PREFIX="$TOOLCHAIN_PREFIX" lk2nd-msm8909 \
    LK2ND_COMPATIBLE="lenovo,lxf-p5100" \
    LK2ND_DTB_HINT="qcom-msm8909-lenovo-lxf-p5100" \
    LK2ND_DISPLAY=cont-splash \
    LK2ND_RAMOOPS_DEFAULT="1" \
    CHEIP_FASTBOOT_WINDOW=6000 \
    -j"$(nproc)"

mkdir -p "$CHEIP_OUT"
cp build-lk2nd-msm8909/lk2nd.img "$CHEIP_OUT/lk2nd-msm8909.img"
