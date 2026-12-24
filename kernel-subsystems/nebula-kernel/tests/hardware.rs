mod common;
use common::Dtb;
use nebula_core::fbcon::{FbCon, Pixels};
use nebula_core::fdt::{self, Framebuffer, GicKind, PixelFormat, PsciConduit, UartKind};
use nebula_core::font::FONT;
use nebula_core::layout::{Layout, LayoutError, Mapping};
use nebula_core::uart::{self, Mmio};

const MB: u64 = 1 << 20;

/// An msm8974-shaped board: RAM at 0, devices high, aliases, no PSCI. `chosen` comes
/// before the reserved memory its screen points to.
fn phone(timer_cells: usize) -> Vec<u8> {
    let mut d = Dtb::default();
    d.reserve(0x0010_0000, 0x1000);
    d.begin("");
    d.cells("#address-cells", &[1]);
    d.cells("#size-cells", &[1]);
    d.begin("chosen");
    d.cells("#address-cells", &[1]);
    d.cells("#size-cells", &[1]);
    d.prop("ranges", &[]);
    d.text("stdout-path", "serial0:115200n8");
    d.begin("framebuffer");
    d.text("compatible", "simple-framebuffer");
    d.cells("memory-region", &[7]);
    d.text("format", "a8r8g8b8");
    d.cells("width", &[720]);
    d.cells("height", &[1280]);
    d.cells("stride", &[2880]);
    d.end();
    d.end();
    d.begin("aliases");
    d.text("serial0", "/soc/serial@f991e000");
    d.end();
    d.begin("memory@0");
    d.text("device_type", "memory");
    d.cells("reg", &[0, 0x8000_0000]);
    d.end();
    d.begin("reserved-memory");
    d.cells("#address-cells", &[1]);
    d.cells("#size-cells", &[1]);
    d.prop("ranges", &[]);
    d.begin("framebuffer@3200000");
    d.cells("reg", &[0x0320_0000, 0x0080_0000]);
    d.prop("no-map", &[]);
    d.cells("phandle", &[7]);
    d.end();
    d.begin("tz@fc00000");
    d.cells("reg", &[0x0fc0_0000, 0x0016_0000]);
    d.prop("no-map", &[]);
    d.end();
    d.end();
    d.begin("soc");
    d.cells("#address-cells", &[1]);
    d.cells("#size-cells", &[1]);
    d.prop("ranges", &[]);
    d.begin("interrupt-controller@f9000000");
    d.text("compatible", "qcom,msm-qgic2");
    d.cells("reg", &[0xf900_0000, 0x1000, 0xf900_2000, 0x1000]);
    d.end();
    // A second, enabled UART that is not the console.
    d.begin("serial@f991d000");
    d.text("compatible", "qcom,msm-uartdm");
    d.cells("reg", &[0xf991_d000, 0x1000]);
    d.end();
    d.begin("serial@f991e000");
    d.text("compatible", "qcom,msm-uartdm");
    d.cells("reg", &[0xf991_e000, 0x1000]);
    d.text("status", "disabled");
    d.end();
    d.end();
    d.begin("timer");
    d.text("compatible", "arm,armv7-timer");
    if timer_cells == 3 {
        d.cells("interrupts", &[1, 2, 8, 1, 3, 8, 1, 4, 8, 1, 1, 8]);
    } else {
        d.cells(
            "interrupts",
            &[1, 13, 8, 0, 1, 14, 8, 0, 1, 11, 8, 0, 1, 10, 8, 0],
        );
    }
    d.cells("clock-frequency", &[19_200_000]);
    d.end();
    d.end();
    d.finish()
}

#[test]
fn fdt_reads_a_phone_shaped_tree() {
    let p = fdt::parse(&phone(3)).unwrap();
    assert_eq!(
        p.uart,
        Some((UartKind::UartDm, 0xf991_e000)),
        "stdout-path wins"
    );
    assert_eq!(
        p.gic,
        GicKind::V2 {
            dist: 0xf900_0000,
            cpu: 0xf900_2000
        }
    );
    assert_eq!(
        (p.timer_irq, p.timer_hz, p.psci),
        (19, 19_200_000, PsciConduit::Absent)
    );
    let fb = p.fb.unwrap();
    assert_eq!(
        (fb.base, fb.size, fb.width, fb.height),
        (0x0320_0000, 0x0080_0000, 720, 1280)
    );
    assert_eq!(p.reserved().len(), 3);
    assert_eq!(fdt::parse(&phone(4)).unwrap().timer_irq, 30);
}

#[test]
fn fdt_translates_addresses_through_bus_ranges() {
    let mut d = Dtb::default();
    d.begin("");
    d.cells("#address-cells", &[2]);
    d.cells("#size-cells", &[2]);
    d.begin("memory@80000000");
    d.cells("reg", &[0, 0x8000_0000, 1, 0x8000_0000]);
    d.end();
    d.begin("soc@0");
    d.cells("#address-cells", &[1]);
    d.cells("#size-cells", &[1]);
    d.cells("ranges", &[0x1000, 0, 0xa000_0000, 0x10_0000]);
    d.begin("serial@3000");
    d.text("compatible", "qcom,geni-debug-uart");
    d.cells("reg", &[0x3000, 0x100]);
    d.end();
    d.begin("serial@900000");
    d.text("compatible", "arm,pl011");
    d.cells("reg", &[0x90_0000, 0x100]); // outside every range: unusable
    d.end();
    d.end();
    d.end();
    let p = fdt::parse(&d.finish()).unwrap();
    assert_eq!(p.uart, Some((UartKind::Geni, 0xa000_2000)));
    assert_eq!(p.banks()[0].size, 0x1_8000_0000);
}

#[test]
fn fdt_rejects_a_screen_that_does_not_fit_its_memory() {
    let mut t = phone(3);
    let width = 720u32.to_be_bytes();
    let at = t.windows(4).position(|w| w == width).unwrap();
    t[at..at + 4].copy_from_slice(&4000u32.to_be_bytes()); // wider than the stride
    assert_eq!(fdt::parse(&t).unwrap().fb, None);
}

#[test]
fn layout_plans_ram_at_zero() {
    let p = fdt::parse(&phone(3)).unwrap();
    let l = Layout::new(&p, (0x8000, 0x6_0000), MB, 1 << 32).unwrap();
    assert_eq!(
        (l.ram_start, l.ram_end),
        (0, 1 << 30),
        "capped to the image's 1 GiB"
    );
    assert_eq!(l.map(0x0400_0000, MB), Mapping::Ram);
    assert_eq!(l.map(0x0fc0_0000, MB), Mapping::Unmapped);
    assert_eq!(
        l.map(0x0fd0_0000, MB),
        Mapping::Unmapped,
        "a partly reserved block"
    );
    assert_eq!(
        l.map(0x0320_0000, MB),
        Mapping::Device,
        "the screen stays reachable"
    );
    assert_eq!(l.map(0x4000_0000, MB), Mapping::Device, "beyond the window");
    assert_eq!(l.map(0xf990_0000, MB), Mapping::Device);
    let mut held = vec![];
    l.for_each_unusable(|a, n| held.push((a, n)));
    let is_held = |x: u64| held.iter().any(|&(a, n)| x >= a && x < a + n);
    for x in [
        0x0010_0000,
        0x0320_0000,
        0x039f_ffff,
        0x0fc0_0000,
        0x0fd7_ffff,
    ] {
        assert!(is_held(x), "{x:#x}");
    }
    assert!(!is_held(0x0400_0000) && !is_held(0x0009_0000));
}

#[test]
fn layout_refuses_bad_load_addresses() {
    let p = fdt::parse(&phone(3)).unwrap();
    let try_at = |a, b| Layout::new(&p, (a, b), MB, 1 << 32).map(|_| ());
    assert_eq!(
        try_at(0x9000_0000, 0x9000_1000),
        Err(LayoutError::ImageOutsideRam)
    );
    assert_eq!(
        try_at(0x000f_0000, 0x0011_0000),
        Err(LayoutError::ImageOutsideRam),
        "crosses a block"
    );
    assert_eq!(
        try_at(0x0fc0_8000, 0x0fc1_0000),
        Err(LayoutError::ImageReserved)
    );
    assert_eq!(
        try_at(0x0330_0000, 0x0331_0000),
        Err(LayoutError::ImageReserved),
        "on the screen"
    );
}

struct Regs {
    status: std::collections::HashMap<usize, u32>,
    writes: Vec<(usize, u32)>,
}
impl Mmio for Regs {
    fn read(&mut self, o: usize) -> u32 {
        *self.status.get(&o).unwrap_or(&0)
    }
    fn write(&mut self, o: usize, v: u32) {
        self.writes.push((o, v));
    }
}

fn sent(kind: UartKind, status: &[(usize, u32)]) -> Vec<(usize, u32)> {
    let mut r = Regs {
        status: status.iter().copied().collect(),
        writes: vec![],
    };
    uart::put(kind, &mut r, b'A');
    r.writes
}

#[test]
fn uart_register_sequences() {
    assert_eq!(sent(UartKind::Pl011, &[(0x30, 1)]), [(0x00, 65)]);
    assert_eq!(
        sent(UartKind::Pl011, &[]),
        [(0x30, 0x301), (0x00, 65)],
        "enables a disabled port"
    );
    assert_eq!(
        sent(UartKind::UartDm, &[(0x08, 0b1100)]),
        [(0x10, 0x300), (0x40, 1), (0x70, 65)]
    );
    assert_eq!(
        sent(UartKind::Geni, &[(0x610, 1)]),
        [
            (0x618, 1),
            (0x270, 1),
            (0x600, 1 << 27),
            (0x700, 65),
            (0x618, 1)
        ]
    );
}

#[test]
fn uart_never_hangs_on_dead_hardware() {
    for k in [UartKind::Pl011, UartKind::UartDm, UartKind::Geni] {
        assert!(!sent(k, &[]).is_empty()); // returns although no status bit ever sets
    }
}

struct Screen(Vec<u8>);
impl Pixels for Screen {
    fn store(&mut self, o: u64, v: u32, n: u32) {
        let o = o as usize;
        self.0[o..o + n as usize].copy_from_slice(&v.to_le_bytes()[..n as usize]);
    }
}

/// Read a character cell back from the pixels.
fn decode(s: &Screen, fb: &Framebuffer, col: u32, row: u32) -> u8 {
    let scale = (fb.width / 480).max(1);
    let mut glyph = [0u8; 8];
    for (y, line) in glyph.iter_mut().enumerate() {
        for x in 0..8 {
            let px = (col * 8 + x) * scale;
            let py = (row * 8 + y as u32) * scale;
            let at = (py * fb.stride + px * fb.format.bytes()) as usize;
            if s.0[at] != 0 {
                *line |= 1 << x;
            }
        }
    }
    (32..127)
        .find(|&c| FONT[c] == glyph)
        .map_or(b'?', |c| c as u8)
}

#[test]
fn screen_text_in_every_pixel_format_with_scaling_and_wrap() {
    for (format, width) in [
        (PixelFormat::Rgb565, 480),
        (PixelFormat::Rgb888, 480),
        (PixelFormat::Xrgb8888, 1080),
    ] {
        let stride = width * format.bytes() + 12; // padded rows
        let fb = Framebuffer {
            base: 0,
            size: (stride * 64) as u64,
            width,
            height: 64,
            stride,
            format,
        };
        let mut s = Screen(vec![0x55; fb.size as usize]);
        let mut c = FbCon::new(fb).unwrap();
        c.clear(&mut s);
        let (cols, rows) = c.size();
        for b in b"Nebula 42\nok" {
            c.put(&mut s, *b);
        }
        let line = |s: &Screen, r, n| (0..n).map(|col| decode(s, &fb, col, r)).collect::<Vec<_>>();
        assert_eq!(line(&s, 0, 9), b"Nebula 42");
        assert_eq!(line(&s, 1, 3), b"ok ");
        for _ in 0..rows * cols * 2 {
            c.put(&mut s, b'x'); // wraps repeatedly without leaving the buffer
        }
        assert!(s.0.chunks(stride as usize).all(|r| {
            r[(width * format.bytes()) as usize..]
                .iter()
                .all(|&b| b == 0x55)
        }));
    }
}

#[test]
fn screen_too_small_is_refused() {
    let fb = Framebuffer {
        base: 0,
        size: 64,
        width: 4,
        height: 4,
        stride: 16,
        format: PixelFormat::Xrgb8888,
    };
    assert!(FbCon::new(fb).is_none());
}
