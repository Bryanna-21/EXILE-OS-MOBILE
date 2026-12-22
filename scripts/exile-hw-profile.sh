#!/usr/bin/env sh
set -eu

raw_os="$(uname -s 2>/dev/null || echo unknown)"
case "$raw_os" in
  Linux)  OS="linux" ;;
  MINGW*|MSYS*|CYGWIN*) OS="windows-host" ;;
  Darwin) OS="macos-host" ;;
  *)      OS="unknown($raw_os)" ;;
esac

raw_arch="$(uname -m 2>/dev/null || echo unknown)"
case "$raw_arch" in
  aarch64|arm64) ARCH="aarch64" ;;
  armv7*|armhf)  ARCH="armv7" ;;
  x86_64|amd64)  ARCH="x86_64" ;;
  i*86)          ARCH="x86" ;;
  riscv64)       ARCH="riscv64" ;;
  *)             ARCH="unknown($raw_arch)" ;;
esac

if [ -d /sys/firmware/devicetree/base ]; then
  FW="devicetree"
elif [ -d /sys/firmware/efi ]; then
  FW="uefi"
else
  FW="legacy-or-container"
fi

MODEL="unknown"
if [ -r /sys/firmware/devicetree/base/model ]; then
  MODEL="$(tr -d '\000' < /sys/firmware/devicetree/base/model)"
elif [ -r /sys/class/dmi/id/product_name ]; then
  MODEL="$(cat /sys/class/dmi/id/product_name)"
fi

HAS_BINDER="no"
if [ -e /dev/binderfs/binder ] || [ -e /dev/binder ]; then
  HAS_BINDER="yes"
fi

HAS_PSI="no"
if [ -r /proc/pressure/memory ] && [ -r /proc/pressure/cpu ]; then
  HAS_PSI="yes"
fi

HAS_DRM="no"
if ls /dev/dri/renderD* /dev/dri/card* >/dev/null 2>&1; then
  HAS_DRM="yes"
fi

ANDROID_MODE="unavailable"
if [ "$OS" = "linux" ] && [ "$HAS_BINDER" = "yes" ] && [ "$HAS_PSI" = "yes" ]; then
  ANDROID_MODE="waydroid-ready"
fi

if [ "$OS" != "linux" ]; then
  WIN_MODE="host-native"
else
  case "$ARCH" in
    x86_64)  WIN_MODE="wine-native" ;;
    aarch64) WIN_MODE="box64-wine" ;;
    armv7)   WIN_MODE="box86-wine" ;;
    riscv64) WIN_MODE="experimental-translation" ;;
    *)       WIN_MODE="unsupported" ;;
  esac
fi

echo "EXILE_OS=$OS"
echo "EXILE_ARCH=$ARCH"
echo "EXILE_FIRMWARE=$FW"
echo "EXILE_MODEL=$MODEL"
echo "EXILE_CAP_BINDER=$HAS_BINDER"
echo "EXILE_CAP_PSI=$HAS_PSI"
echo "EXILE_CAP_DRM=$HAS_DRM"
echo "EXILE_ANDROID_LAYER=$ANDROID_MODE"
echo "EXILE_WINDOWS_LAYER=$WIN_MODE"
