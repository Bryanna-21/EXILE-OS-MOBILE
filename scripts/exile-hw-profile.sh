#!/usr/bin/env sh
set -eu

# Detect CPU architecture normalized to EXILE/Alpine ABI names
raw_arch="$(uname -m 2>/dev/null || echo unknown)"
case "$raw_arch" in
  aarch64|arm64) ARCH="aarch64" ;;
  armv7*|armhf)  ARCH="armv7" ;;
  x86_64|amd64)  ARCH="x86_64" ;;
  i*86)          ARCH="x86" ;;
  riscv64)       ARCH="riscv64" ;;
  *)             ARCH="unknown($raw_arch)" ;;
esac

# Detect firmware / boot interface
if [ -d /sys/firmware/devicetree/base ]; then
  FW="devicetree"
elif [ -d /sys/firmware/efi ]; then
  FW="uefi"
else
  FW="legacy-or-container"
fi

# Detect board / SoC model string safely
MODEL="unknown"
if [ -r /sys/firmware/devicetree/base/model ]; then
  MODEL="$(tr -d '\000' < /sys/firmware/devicetree/base/model)"
elif [ -r /sys/class/dmi/id/product_name ]; then
  MODEL="$(cat /sys/class/dmi/id/product_name)"
fi

# Detect core capabilities for universal compatibility layers
HAS_BINDER="no"
if [ -e /dev/binderfs/binder ] || [ -e /dev/binder ]; then
  HAS_BINDER="yes"
fi

HAS_PSI="no"
if [ -r /proc/pressure/memory ] && [ -r /proc/pressure/cpu ]; then
  HAS_PSI="yes"
fi

HAS_DRM="no"
if ls /dev/dri/renderD* >/dev/null 2>&1 || ls /dev/dri/card* >/dev/null 2>&1; then
  HAS_DRM="yes"
fi

# Determine translation / container eligibility
ANDROID_MODE="unavailable"
[ "$HAS_BINDER" = "yes" ] && [ "$HAS_PSI" = "yes" ] && ANDROID_MODE="waydroid-ready"

WIN_MODE="wine-native"
[ "$ARCH" = "aarch64" ] && WIN_MODE="box64-wine"
[ "$ARCH" = "armv7" ] && WIN_MODE="box86-wine"
[ "$ARCH" = "riscv64" ] && WIN_MODE="experimental-translation"

echo "EXILE_ARCH=$ARCH"
echo "EXILE_FIRMWARE=$FW"
echo "EXILE_MODEL=$MODEL"
echo "EXILE_CAP_BINDER=$HAS_BINDER"
echo "EXILE_CAP_PSI=$HAS_PSI"
echo "EXILE_CAP_DRM=$HAS_DRM"
echo "EXILE_ANDROID_LAYER=$ANDROID_MODE"
echo "EXILE_WINDOWS_LAYER=$WIN_MODE"
