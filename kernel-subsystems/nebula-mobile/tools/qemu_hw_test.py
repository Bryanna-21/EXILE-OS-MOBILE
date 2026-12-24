#!/usr/bin/env python3
"""Boot the kernel on QEMU machines altered to look more like phones, and judge the result.

Cases: GICv3 (AArch64), reserved memory plus a bootloader framebuffer, and a machine with
a screen but no serial port at all. Screen text is decoded from a memory dump of the
framebuffer using the kernel's own font. Needs QEMU and dtc. Build first (./build.sh)."""
import os, re, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FB, W, H = 0x4C000000, 720, 1280
ARCH = {"aarch64": ("qemu-system-aarch64", "cortex-a53", "Image"),
        "armv7": ("qemu-system-arm", "cortex-a7", "zImage")}
NODES = """
/ {
    reserved-memory {
        #address-cells = <2>; #size-cells = <2>; ranges;
        secure@4a000000 { reg = <0 0x4a000000 0 0x400000>; no-map; };
        fbmem: screen@4c000000 { reg = <0 0x4c000000 0 0x800000>; no-map; };
    };
};
&{/chosen} {
    #address-cells = <2>; #size-cells = <2>; ranges;
    framebuffer {
        compatible = "simple-framebuffer";
        memory-region = <&fbmem>;
        width = <%d>; height = <%d>; stride = <%d>; format = "x8r8g8b8";
    };
};
""" % (W, H, W * 4)


def font():
    src = open(os.path.join(ROOT, "src/font.rs")).read()
    rows = re.findall(r"\[((?:0x[0-9a-f]{2}, ){7}0x[0-9a-f]{2})\]", src)
    return {tuple(int(x, 16) for x in r.split(", ")): chr(i)
            for i, r in enumerate(rows) if 32 <= i < 127}


def decode(raw, glyphs):
    lines, stride = [], W * 4
    for row in range(H // 8):
        line = ""
        for col in range(W // 8):
            cell = tuple(
                sum(1 << x for x in range(8) if raw[(row * 8 + y) * stride + (col * 8 + x) * 4])
                for y in range(8))
            line += glyphs.get(cell, "?")
        lines.append(line.rstrip())
    return "\n".join(lines).rstrip()


def run(arch, gic, screen, serial_port, tmp):
    qemu, cpu, image = ARCH[arch]
    machine = f"virt,gic-version={gic}"
    base = [qemu, "-machine", machine, "-cpu", cpu, "-m", "256M", "-nic", "none"]
    dtb = os.path.join(tmp, "m.dtb")
    subprocess.run(base[:2] + [machine + f",dumpdtb={dtb}"] + base[3:] + ["-display", "none"],
                   check=True, capture_output=True)
    # QEMU dumps a 1 MiB padded tree and pads it again on load, past the 2 MiB limit of
    # the arm64 boot protocol. Compact it first.
    subprocess.run(["dtc", "-q", "-I", "dtb", "-O", "dtb", "-o", dtb, dtb], check=True)
    if screen:
        dts = subprocess.run(["dtc", "-q", "-I", "dtb", "-O", "dts", dtb],
                             check=True, capture_output=True, text=True).stdout
        subprocess.run(["dtc", "-q", "-I", "dts", "-O", "dtb", "-o", dtb], check=True,
                       input=dts + NODES, text=True, capture_output=True)
    if not serial_port:
        subprocess.run(["fdtput", "-r", dtb, "/pl011@9000000"], check=True)
    log, dump = os.path.join(tmp, "serial.log"), os.path.join(tmp, "fb.raw")
    open(log, "w").close()
    q = subprocess.Popen(base + ["-display", "none", "-monitor", "stdio", "-serial", f"file:{log}",
                                 "-dtb", dtb, "-kernel", os.path.join(ROOT, "dist", arch, image)],
                         stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                         text=True)
    shown, serial, glyphs = "", "", font()
    deadline = time.time() + 90
    try:
        while time.time() < deadline:
            time.sleep(1)
            serial = open(log, errors="replace").read()
            if screen and q.poll() is None:
                if os.path.exists(dump):
                    os.remove(dump)
                q.stdin.write(f"pmemsave {FB:#x} {W * H * 4} \"{dump}\"\n")
                q.stdin.flush()
                time.sleep(1)
                if os.path.exists(dump) and os.path.getsize(dump) == W * H * 4:
                    shown = decode(open(dump, "rb").read(), glyphs)
            if "SELFTEST: " in (shown if screen else serial):
                break
            if q.poll() is not None:
                serial = open(log, errors="replace").read()
                break
        # A machine with a screen must stay on so the log can be read.
        stayed_on = q.poll() is None
    finally:
        if q.poll() is None:
            q.kill()
        q.wait()
    return serial, shown, stayed_on


def main():
    cases = [("aarch64", 3, False, True), ("aarch64", 2, True, True), ("armv7", 2, True, True),
             ("aarch64", 3, True, False), ("armv7", 2, True, False)]
    failed = 0
    for arch, gic, screen, port in cases:
        name = f"{arch} gicv{gic}{' screen' if screen else ''}{'' if port else ' no-serial'}"
        with tempfile.TemporaryDirectory() as tmp:
            serial, shown, stayed_on = run(arch, gic, screen, port, tmp)
        text = shown if screen else serial
        ok = "SELFTEST: PASS" in text and not re.search(r"\[FAIL\]|FATAL|PANIC", text)
        if screen:
            ok = ok and "[ ok ] no-map reserved memory is not mapped" in shown and stayed_on
            ok = ok and (("SELFTEST: PASS" in serial) if port else serial == "")
        done = re.search(r"-- done: .*? --", text)
        print(f"{'PASS' if ok else 'FAIL'} {name:34} {done.group(0) if done else ''}")
        if "-v" in sys.argv or not ok:
            print(text)
        failed += not ok
    print(f"hardware-like cases: {len(cases) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
