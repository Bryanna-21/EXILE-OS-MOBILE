#!/usr/bin/env python3
"""Write an Android boot image, header version 0 (what these phones' bootloaders read)."""
import argparse, gzip, hashlib, struct, sys


def empty_ramdisk():
    """A valid, empty initramfs: some bootloaders refuse an image without one."""
    name = b"TRAILER!!!\0"
    fields = [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, len(name), 0]
    record = b"070701" + b"".join(b"%08x" % f for f in fields) + name
    record += b"\0" * (-len(record) % 4)
    return gzip.compress(record + b"\0" * (-len(record) % 512), mtime=0)


def build(kernel, ramdisk, base, kernel_off, ramdisk_off, second_off, tags_off, page, cmdline):
    if len(cmdline) >= 512:
        raise ValueError("command line too long")
    sha = hashlib.sha1()
    for part in (kernel, ramdisk, b""):
        sha.update(part)
        sha.update(struct.pack("<I", len(part)))
    header = struct.pack(
        "<8s10I16s512s32s1024s", b"ANDROID!",
        len(kernel), base + kernel_off, len(ramdisk), base + ramdisk_off,
        0, base + second_off, base + tags_off, page, 0, 0,
        b"", cmdline.encode(), sha.digest(), b"")

    def paged(data):
        return data + b"\0" * (-len(data) % page)

    return paged(header) + paged(kernel) + paged(ramdisk)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--kernel", required=True)
    p.add_argument("--ramdisk")
    p.add_argument("--base", type=lambda v: int(v, 0), default=0)
    p.add_argument("--kernel_offset", type=lambda v: int(v, 0), required=True)
    p.add_argument("--ramdisk_offset", type=lambda v: int(v, 0), required=True)
    p.add_argument("--second_offset", type=lambda v: int(v, 0), default=0x00F00000)
    p.add_argument("--tags_offset", type=lambda v: int(v, 0), required=True)
    p.add_argument("--pagesize", type=int, choices=(2048, 4096), required=True)
    p.add_argument("--cmdline", default="")
    p.add_argument("-o", "--output", required=True)
    a = p.parse_args()
    with open(a.kernel, "rb") as f:
        kernel = f.read()
    ramdisk = empty_ramdisk()
    if a.ramdisk:
        with open(a.ramdisk, "rb") as f:
            ramdisk = f.read()
    image = build(kernel, ramdisk, a.base, a.kernel_offset, a.ramdisk_offset,
                  a.second_offset, a.tags_offset, a.pagesize, a.cmdline)
    with open(a.output, "wb") as f:
        f.write(image)


if __name__ == "__main__":
    sys.exit(main())
