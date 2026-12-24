#!/usr/bin/env bash
# Usage: ./build.sh [aarch64|armv7|all]   (default: all)
# Needs rustc >= 1.85 with the standard library sources (rustup component add rust-src)
# and llvm-objcopy. No precompiled cross target is needed.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export RUSTC_BOOTSTRAP=1
OBJCOPY="${OBJCOPY:-$(command -v llvm-objcopy || command -v llvm-objcopy-18 || true)}"
[[ -n "$OBJCOPY" ]] || { echo "need llvm-objcopy (or set OBJCOPY)" >&2; exit 2; }

# A board file fixes the architecture and the address the bootloader loads the kernel at.
if [[ -n "${BOARD:-}" ]]; then
  # shellcheck source=/dev/null
  source "$BOARD"
  export NEBULA_LOAD_ADDR="$LOAD_ADDR"
  BOARD_NAME="$(basename "$BOARD" .env)"
  set -- "$ARCH"
else
  unset NEBULA_LOAD_ADDR
  BOARD_NAME=""
fi

build() { # name target image
  cargo build --release --bin nebula-mobile --target "$2" \
    -Zbuild-std=core,compiler_builtins -Zbuild-std-features=compiler-builtins-mem
  local out="$1${BOARD_NAME:+-$BOARD_NAME}"
  mkdir -p "dist/$out"
  cp "target/$2/release/nebula-mobile" "dist/$out/nebula-mobile.elf"
  "$OBJCOPY" -O binary "dist/$out/nebula-mobile.elf" "dist/$out/$3"
  if [[ $1 == armv7 ]]; then
    # Pad to the size in the zImage header so an appended DTB starts where loaders look.
    local end
    end="$(od -An -tu4 -j44 -N4 "dist/$out/$3" | tr -d ' ')"
    truncate -s "$end" "dist/$out/$3"
  fi
  echo "built dist/$out/$3"
  # The user program (AArch64 only; the loader has no ARMv7 path).
  if [[ $1 == aarch64 ]]; then
    ( cd user/init && cargo build --release --target "$2" \
        -Zbuild-std=core,compiler_builtins -Zbuild-std-features=compiler-builtins-mem )
    cp "user/init/target/$2/release/init" "dist/$out/init.elf"
    echo "built dist/$out/init.elf"
  fi
}

case "${1:-all}" in
  aarch64) build aarch64 aarch64-unknown-none-softfloat Image ;;
  armv7)   build armv7 armv7a-none-eabi zImage ;;
  all)     "$0" aarch64; "$0" armv7 ;;
  *) echo "usage: $0 [aarch64|armv7|all]" >&2; exit 2 ;;
esac
