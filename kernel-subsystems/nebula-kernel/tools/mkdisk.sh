#!/usr/bin/env bash
# Make the FAT32 test disk holding the user program. Needs dosfstools and mtools.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export MTOOLS_SKIP_CHECK=1
MKFS="$(command -v mkfs.fat || echo /usr/sbin/mkfs.fat)"
[[ -f dist/aarch64/init.elf ]] || { echo "build first: ./build.sh aarch64" >&2; exit 2; }
rm -f dist/disk.img
"$MKFS" -C -F 32 -s 1 -n NEBULA dist/disk.img 40960 >/dev/null
mcopy -i dist/disk.img dist/aarch64/init.elf ::INIT.ELF
printf '  Nebula Mobile test disk\n' | mcopy -i dist/disk.img - ::MOTD.TXT
echo "built dist/disk.img"
