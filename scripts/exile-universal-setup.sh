#!/usr/bin/env sh
set -eu

WITH_WAYDROID=0
WITH_FLATPAK=1
WITH_WINE=0
DRY_RUN=0

for arg in "$@"; do
  case "$arg" in
    --with-waydroid) WITH_WAYDROID=1 ;;
    --with-wine) WITH_WINE=1 ;;
    --no-flatpak) WITH_FLATPAK=0 ;;
    --dry-run) DRY_RUN=1 ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

echo "[EXILE OS] Checking architecture and kernel prerequisites..."
uname -m
test -e /proc/pressure/cpu && echo "PSI: OK" || echo "PSI: MISSING (check psi=1 cmdline)"

if [ "$WITH_FLATPAK" -eq 1 ]; then
  if command -v flatpak >/dev/null 2>&1; then
    echo "Flatpak: OK"
  else
    echo "Flatpak: NOT INSTALLED"
  fi
fi

if [ "$WITH_WAYDROID" -eq 1 ]; then
  if [ -e /dev/binderfs/binder ] || [ -e /dev/binder ]; then
    echo "Binder: OK"
  else
    echo "Binder: MISSING (mount binderfs or check CONFIG_ANDROID_BINDERFS)"
  fi
  if command -v waydroid >/dev/null 2>&1; then
    echo "[EXILE OS] Waydroid binary present; run 'waydroid init' post-boot."
    [ "$DRY_RUN" -eq 0 ] && echo "[EXILE OS] Ready for container init."
  else
    echo "[EXILE OS] Waydroid: NOT INSTALLED"
  fi
fi

if [ "$WITH_WINE" -eq 1 ]; then
  echo "[EXILE OS] Box64+Wine requested: install only on targets with headroom."
fi
