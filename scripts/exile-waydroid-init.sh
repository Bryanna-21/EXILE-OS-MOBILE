#!/usr/bin/env sh
set -eu

ACTION="status"
DRY_RUN=0

for arg in "$@"; do
  case "$arg" in
    --status) ACTION="status" ;;
    --init) ACTION="init" ;;
    --dry-run) DRY_RUN=1 ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

check_binder() {
  if [ -e /dev/binderfs/binder ] || [ -e /dev/binder ]; then
    echo "Binder: OK"
  else
    echo "Binder: MISSING (check CONFIG_ANDROID_BINDERFS / mount)"
  fi
}

check_psi() {
  if [ -r /proc/pressure/memory ] && [ -r /proc/pressure/cpu ]; then
    echo "PSI: OK"
  else
    echo "PSI: MISSING (verify psi=1 in kernel cmdline)"
  fi
}

check_binder
check_psi

if ! command -v waydroid >/dev/null 2>&1; then
  echo "Waydroid: NOT INSTALLED"
  exit 0
fi

case "$ACTION" in
  status)
    echo "Waydroid: INSTALLED (use --init to initialize container)"
    ;;
  init)
    if [ "$DRY_RUN" -eq 1 ]; then
      echo "[dry-run] would run: waydroid init"
      exit 0
    fi
    if [ "$(id -u)" -ne 0 ]; then
      echo "Error: waydroid init requires root privileges." >&2
      exit 1
    fi
    waydroid init
    ;;
esac
