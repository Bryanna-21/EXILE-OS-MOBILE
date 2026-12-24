use nebula_core::fdt::{self, FdtError, GicKind, PsciConduit, UartKind};
use nebula_core::frame::{FrameAlloc, FrameError, PAGE};
use nebula_core::pt::{self, Kind};
use nebula_core::sched::{MAX_THREADS, Scheduler, State};

const A: &[u8] = include_bytes!("virt-gicv2.dtb");
const B: &[u8] = include_bytes!("virt-gicv2-1g-4cpu.dtb");
const C: &[u8] = include_bytes!("virt-gicv3.dtb");

#[test]
fn fdt_real_qemu_gicv2_128m() {
    let i = fdt::parse(A).unwrap();
    assert_eq!(i.banks()[0].base, 0x4000_0000);
    assert_eq!((i.banks()[0].size, i.cpus), (128 << 20, 1));
    assert_eq!(
        i.gic,
        GicKind::V2 {
            dist: 0x0800_0000,
            cpu: 0x0801_0000
        }
    );
    assert_eq!(i.uart, Some((UartKind::Pl011, 0x0900_0000)));
    assert_eq!(i.timer_irq, 30);
    assert_ne!(i.psci, PsciConduit::Absent);
}

#[test]
fn fdt_real_qemu_1g_4cpu() {
    let i = fdt::parse(B).unwrap();
    assert_eq!((i.banks()[0].size, i.cpus), (1 << 30, 4));
}

#[test]
fn fdt_real_qemu_gicv3() {
    let i = fdt::parse(C).unwrap();
    assert!(
        matches!(
            i.gic,
            GicKind::V3 {
                dist: 0x0800_0000,
                redist: 0x080a_0000,
                ..
            }
        ),
        "{:?}",
        i.gic
    );
}

#[test]
fn fdt_rejects_garbage_and_every_truncation() {
    assert_eq!(fdt::parse(&[]), Err(FdtError::TooSmall));
    let mut bad = A.to_vec();
    bad[0] ^= 1;
    assert_eq!(fdt::parse(&bad), Err(FdtError::BadMagic));
    for n in 0..A.len() {
        // Must never panic; anything shorter than totalsize must be an error.
        assert!(fdt::parse(&A[..n]).is_err(), "truncation at {n} accepted");
    }
}

#[test]
fn fdt_fuzz_bitflips_never_panic() {
    let mut x = 0x1234_5678_9abc_def0u64;
    for _ in 0..20000 {
        let mut d = A.to_vec();
        for _ in 0..4 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let i = (x as usize) % d.len();
            d[i] ^= 1 << ((x >> 40) & 7);
        }
        let _ = fdt::parse(&d);
    }
}

#[test]
fn frames_alloc_free_reuse_and_double_free() {
    let mut bits = [0u64; 4];
    let mut f = FrameAlloc::new(&mut bits, 0x4000_0000, 100).unwrap();
    assert_eq!(f.free_frames(), 100);
    let a = f.alloc().unwrap();
    let b = f.alloc_contig(4).unwrap();
    assert_eq!(a, 0x4000_0000);
    assert_eq!(b, 0x4000_0000 + PAGE);
    assert_eq!(f.free_frames(), 95);
    f.free_contig(b, 4).unwrap();
    assert_eq!(f.free_contig(b, 4), Err(FrameError::DoubleFree));
    assert_eq!(f.free_contig(a + 1, 1), Err(FrameError::Unaligned));
    assert_eq!(f.free_contig(0x3000_0000, 1), Err(FrameError::OutOfRange));
    assert_eq!(f.free_frames(), 99);
}

#[test]
fn frames_exhaustion_and_padding_bits_never_handed_out() {
    let mut bits = [0u64; 2];
    let mut f = FrameAlloc::new(&mut bits, 0x8000_0000, 70).unwrap();
    let mut got = vec![];
    while let Some(p) = f.alloc() {
        got.push(p);
    }
    assert_eq!(got.len(), 70);
    assert!(got.iter().all(|&p| p < 0x8000_0000 + 70 * PAGE));
    assert_eq!(f.alloc_contig(1), None);
    assert!(FrameAlloc::new(&mut bits[..1], 0, 70).is_err());
}

#[test]
fn frames_contiguous_respects_fragmentation() {
    let mut bits = [0u64; 1];
    let mut f = FrameAlloc::new(&mut bits, 0, 8).unwrap();
    let p: Vec<_> = (0..8).map(|_| f.alloc().unwrap()).collect();
    for i in [1usize, 3, 5] {
        f.free_contig(p[i], 1).unwrap();
    }
    assert_eq!(f.alloc_contig(2), None); // 3 free frames, none adjacent
    f.free_contig(p[2], 1).unwrap();
    assert_eq!(f.alloc_contig(3), Some(p[1]));
}

#[test]
fn frames_reserve_marks_range() {
    let mut bits = [0u64; 1];
    let mut f = FrameAlloc::new(&mut bits, 0x1000, 16).unwrap();
    f.reserve(0x2000, 0x2000);
    assert_eq!(f.free_frames(), 14);
    f.reserve(0x2000, 0x2000); // idempotent
    assert_eq!(f.free_frames(), 14);
    assert_eq!(f.alloc(), Some(0x1000));
    assert_eq!(f.alloc(), Some(0x4000));
}

#[test]
fn pt_never_write_and_execute() {
    for k in [Kind::Text, Kind::Rodata, Kind::Data, Kind::Device] {
        assert!(!pt::is_wx(pt::page_desc(0x4008_0000, k)), "{k:?}");
        assert!(!pt::is_wx(pt::block_desc(0x4000_0000, k)), "{k:?}");
        assert_ne!(pt::attrs(k) & pt::UXN, 0);
    }
    assert_eq!(pt::attrs(Kind::Text) & pt::PXN, 0); // text executes
    assert_ne!(pt::attrs(Kind::Data) & pt::PXN, 0);
    assert_eq!(
        pt::page_desc(0x4008_1234, Kind::Data) & pt::ADDR_MASK,
        0x4008_1000
    );
    assert_eq!(pt::table_desc(0x4010_0000) & 3, 3);
}

fn mk(s: &mut Scheduler, sp: usize, p: u8) -> usize {
    s.spawn(sp, p).unwrap()
}

#[test]
fn sched_round_robin_same_priority() {
    let mut s = Scheduler::new();
    let (a, b, c) = (mk(&mut s, 0xa, 5), mk(&mut s, 0xb, 5), mk(&mut s, 0xc, 5));
    let mut order = vec![];
    let mut sp = 0usize;
    for _ in 0..6 {
        sp = s.switch(0, sp);
        order.push(s.current(0));
    }
    assert_eq!(order, [a, b, c, a, b, c]);
}

#[test]
fn sched_priority_wins_and_idle_fallback() {
    let mut s = Scheduler::new();
    let lo = mk(&mut s, 1, 2);
    let hi = mk(&mut s, 2, 9);
    s.switch(0, 0);
    assert_eq!(s.current(0), hi);
    s.switch(0, 0);
    assert_eq!(s.current(0), hi); // lower priority starves while hi runnable
    s.exit_current(0);
    s.switch(0, 0);
    assert_eq!(s.current(0), lo);
    s.exit_current(0);
    s.switch(0, 0);
    assert_eq!(s.current(0), 0);
}

#[test]
fn sched_sleep_wakes_at_deadline_not_before() {
    let mut s = Scheduler::new();
    let t = mk(&mut s, 7, 5);
    s.switch(0, 0);
    assert_eq!(s.current(0), t);
    s.sleep_current(0, 3);
    s.switch(0, 0);
    assert_eq!(s.current(0), 0);
    for expect_idle in [true, true, false] {
        s.tick(0);
        s.switch(0, 0);
        assert_eq!(s.current(0) == 0, expect_idle, "now={}", s.now);
    }
    assert_eq!(s.threads[t].state, State::Running);
}

#[test]
fn sched_saves_and_restores_sp_and_reuses_dead_slots() {
    let mut s = Scheduler::new();
    let a = mk(&mut s, 0x100, 5);
    let b = mk(&mut s, 0x200, 5);
    assert_eq!(s.switch(0, 0x999), 0x100); // idle's sp saved, a resumes
    assert_eq!(s.switch(0, 0x111), 0x200); // a's new sp saved
    assert_eq!(s.threads[a].sp, 0x111);
    s.exit_current(0);
    assert_eq!(s.switch(0, 0x222), 0x111);
    let c = mk(&mut s, 0x300, 5);
    assert_eq!(c, b, "dead slot reused");
    for _ in 0..MAX_THREADS {
        let _ = s.spawn(1, 1);
    }
    assert!(s.spawn(1, 1).is_none());
}

#[test]
fn user_pages_are_el0_only_where_intended() {
    for k in [Kind::Text, Kind::Rodata, Kind::Data, Kind::Device] {
        assert_eq!(pt::attrs(k) & pt::AP_EL0, 0, "{k:?} must be kernel-only");
        assert_eq!(
            nebula_core::pt32::policy(k).0 & 0b010,
            0,
            "{k:?} must be kernel-only (v7)"
        );
    }
    assert!(!pt::is_wx(pt::page_desc(0, Kind::UserData)));
    assert!(!pt::is_wx(pt::page_desc(0, Kind::UserText)));
    assert_ne!(pt::attrs(Kind::UserText) & pt::PXN, 0);
}

#[test]
fn armv7_descriptors_match_architecture_bits() {
    use nebula_core::pt32::{section, small_page, table};
    assert_eq!(small_page(0x4000_1000, Kind::Data), 0x4000_1000 | 0x45f);
    assert_eq!(small_page(0x4000_1000, Kind::Text), 0x4000_1000 | 0x65e);
    assert_eq!(
        section(0x4010_0000, Kind::Data, true),
        0x4010_0000 | 0x1_141f
    );
    assert_eq!(
        section(0x4010_0000, Kind::Data, false),
        0x4010_0000 | 0x1_141e
    );
    assert_eq!(table(0x4002_0400), 0x4002_0401);
    for k in [
        Kind::Text,
        Kind::Rodata,
        Kind::Data,
        Kind::Device,
        Kind::UserText,
        Kind::UserData,
    ] {
        let (ap, xn, _) = nebula_core::pt32::policy(k);
        assert!(ap & 0b100 != 0 || xn, "{k:?} is writable and executable");
    }
}

#[test]
fn uaccess_rejects_out_of_range_overflow_and_oversize() {
    use nebula_core::uaccess::{MAX_IO, range_ok};
    let a = [(0x1000u64, 0x2000u64), (0x8000, 0x9000)];
    assert!(range_ok(0x1000, 16, &a));
    assert!(range_ok(0x1ff0, 16, &a));
    assert!(!range_ok(0x1ff1, 16, &a));
    assert!(!range_ok(0x0fff, 2, &a));
    assert!(!range_ok(0x3000, 1, &a));
    assert!(!range_ok(0x1000, 0, &a));
    assert!(!range_ok(0x1000, MAX_IO + 1, &a));
    assert!(!range_ok(u64::MAX - 3, 16, &a));
}

#[test]
fn user_buffers_are_checked_page_by_page() {
    use nebula_core::uaccess::{MAX_IO, pages_ok};
    let mapped = |p: u64| p == 0x1000 || p == 0x2000;
    assert!(pages_ok(0x1ff0, 32, mapped));
    assert!(!pages_ok(0x2ff0, 32, mapped), "runs into an unmapped page");
    assert!(!pages_ok(0x1000, 0, mapped));
    assert!(!pages_ok(0x1000, MAX_IO + 1, |_| true));
    assert!(!pages_ok(u64::MAX - 1, 8, |_| true), "wraps");
}
