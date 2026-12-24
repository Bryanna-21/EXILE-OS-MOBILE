//! Checks against real phone device trees from Linux. Run with tools/phone_dtbs.sh.
use nebula_core::fdt::{self, GicKind, Platform, PsciConduit, UartKind};
use nebula_core::frame::{FrameAlloc, PAGE};
use nebula_core::layout::Layout;

fn load(name: &str) -> Platform {
    let dir = std::env::var("NEBULA_PHONE_DTBS").expect("run tools/phone_dtbs.sh");
    let blob = std::fs::read(format!("{dir}/{name}.filled.dtb")).unwrap();
    let p = fdt::parse(&blob).unwrap();
    println!(
        "{name}: uart={:x?} gic={:x?} timer={}@{} psci={:?} reserved={} fb={:x?}",
        p.uart,
        p.gic,
        p.timer_irq,
        p.timer_hz,
        p.psci,
        p.reserved().len(),
        p.fb
    );
    p
}

/// Plan memory for a kernel loaded at `load`, and check the allocator never gets a
/// reserved page.
fn plan(p: &Platform, load: u64, block: u64, limit: u64) {
    let end = load + 0x6_0000; // a generous image size
    let l = Layout::new(p, (load, end), block, limit).unwrap();
    let count = ((l.ram_end - end) / PAGE) as usize;
    let mut bits = vec![0u64; count.div_ceil(64)];
    let mut f = FrameAlloc::new(&mut bits, end, count).unwrap();
    l.for_each_unusable(|a, n| f.reserve(a, n));
    for r in p.reserved() {
        for page in (r.base..r.base + r.size).step_by(PAGE as usize) {
            assert!(f.is_used(page), "reserved page {page:#x} is allocatable");
        }
    }
    println!(
        "  ram {:#x}..{:#x}, {} MiB free",
        l.ram_start,
        l.ram_end,
        f.free_frames() * 4 / 1024
    );
    assert!(f.free_frames() * PAGE as usize > 256 << 20);
}

const QGIC2: GicKind = GicKind::V2 {
    dist: 0xf900_0000,
    cpu: 0xf900_2000,
};

#[test]
#[ignore = "needs tools/phone_dtbs.sh"]
fn lumia_735() {
    let p = load("qcom-msm8926-microsoft-superman-lte");
    let fb = p.fb.expect("screen");
    assert_eq!(
        (fb.base, fb.width, fb.height, fb.stride),
        (0x0320_0000, 720, 1280, 2880)
    );
    assert_eq!(
        (p.gic, p.timer_irq, p.psci),
        (QGIC2, 19, PsciConduit::Absent)
    );
    plan(&p, 0x8000, 1 << 20, 1 << 32);
}

#[test]
#[ignore = "needs tools/phone_dtbs.sh"]
fn nexus_5() {
    let p = load("qcom-msm8974-lge-nexus5-hammerhead");
    assert_eq!(p.uart, Some((UartKind::UartDm, 0xf991_d000)));
    assert_eq!((p.gic, p.timer_irq, p.timer_hz), (QGIC2, 19, 19_200_000));
    plan(&p, 0x8000, 1 << 20, 1 << 32);
}

fn sdm845(name: &str, height: u32) -> Platform {
    let p = load(name);
    assert!(matches!(
        p.gic,
        GicKind::V3 {
            dist: 0x17a0_0000,
            redist: 0x17a6_0000,
            ..
        }
    ));
    assert_eq!((p.timer_irq, p.psci), (18, PsciConduit::Smc));
    let fb = p.fb.expect("screen");
    assert_eq!((fb.base, fb.width, fb.height), (0x9d40_0000, 1080, height));
    plan(&p, 0x8008_0000, 2 << 20, 1 << 39);
    p
}

#[test]
#[ignore = "needs tools/phone_dtbs.sh"]
fn poco_f1() {
    sdm845("sdm845-xiaomi-beryllium-tianma", 2246);
}

#[test]
#[ignore = "needs tools/phone_dtbs.sh"]
fn oneplus_6t() {
    let p = sdm845("sdm845-oneplus-fajita", 2340);
    assert_eq!(p.uart, Some((UartKind::Geni, 0x00a8_4000)));
}
