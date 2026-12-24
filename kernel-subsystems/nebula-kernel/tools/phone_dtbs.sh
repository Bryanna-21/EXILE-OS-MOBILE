#!/usr/bin/env bash
# Fetch Linux, compile the device trees of the target phones, fill in the RAM size the way
# a bootloader would, and check the kernel's parser and memory planner against them.
# Needs git, cpp, dtc (device-tree-compiler) and about 200 MB of disk.
# Usage: tools/phone_dtbs.sh [existing-linux-checkout]
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
linux="${1:-$root/target/linux}"
out="$root/target/phone-dtbs"
if [[ ! -d "$linux/arch/arm/boot/dts/qcom" ]]; then
  git clone --depth 1 --filter=blob:none --sparse https://github.com/torvalds/linux.git "$linux"
  git -C "$linux" sparse-checkout set arch/arm/boot/dts/qcom arch/arm64/boot/dts/qcom include/dt-bindings include/uapi/linux
fi
mkdir -p "$out"

one() { # arch source memory-reg-cells...
  local arch=$1 name=$2; shift 2
  local dts="$linux/arch/$arch/boot/dts/qcom"
  cpp -nostdinc -undef -D__DTS__ -x assembler-with-cpp -I "$linux/include" -I "$dts" "$dts/$name.dts" -o "$out/$name.pp"
  dtc -q -I dts -O dtb -i "$dts" -o "$out/$name.dtb" "$out/$name.pp"
  cp "$out/$name.dtb" "$out/$name.filled.dtb"
  local node
  node="$(fdtget -l "$out/$name.dtb" / | grep -E '^memory(@|$)' | head -1)"
  fdtput -t x "$out/$name.filled.dtb" "/$node" reg "$@"
}
one arm   qcom-msm8926-microsoft-superman-lte   0 40000000                  # 1 GiB
one arm   qcom-msm8974-lge-nexus5-hammerhead    0 80000000                  # 2 GiB
one arm64 sdm845-xiaomi-beryllium-tianma        0 80000000 1 80000000       # 6 GiB
one arm64 sdm845-oneplus-fajita                 0 80000000 1 80000000       # 6 GiB
git -C "$linux" log -1 --format='Linux commit %H (%cs)'
NEBULA_PHONE_DTBS="$out" cargo test --manifest-path "$root/Cargo.toml" --test phones -- --ignored --nocapture
