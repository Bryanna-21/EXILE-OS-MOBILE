#!/usr/bin/env sh
set -eu

WITH_WAYDROID=0
WITH_FLATPAK=1
WITH_WINE=0

for arg in "$@"; do
  case "$arg" in
    --with-waydroid) WITH_WAYDROID=1 ;;
    --with-wine) WITH_WINE=1 ;;
    --no-flatpak) WITH_FLATPAK=0 ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

echo "[EXILE OS] Checking architecture and kernel prerequisites..."
uname -m
test -e /proc/pressure/cpu && echo "PSI: OK" || echo "PSI: MISSING (check psi=1 cmdline)"

if [ "$WITH_FLATPAK" -eq 1 ]; then
  echo "[EXILE OS] Flatpak enabled (add flathub remote post-boot if needed)."
fi

if [ "$WITH_WAYDROID" -eq 1 ]; then
  echo "[EXILE OS] Waydroid requested: verify binderfs mount and waydroid init."
fi

if [ "$WITH_WINE" -eq 1 ]; then
  echo "[EXILE OS] Box64+Wine requested: install only on targets with headroom."
fi
