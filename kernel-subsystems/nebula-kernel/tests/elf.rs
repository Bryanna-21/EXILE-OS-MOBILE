//! ELF64 parsing and validation.
use nebula_core::elf::*;
use nebula_core::error::KernelError;

const LOW: u64 = 0x40_0000_0000;
const HIGH: u64 = LOW + 0x1f_0000;

fn header() -> [u8; HEADER_BYTES] {
    let mut h = [0; HEADER_BYTES];
    h[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    h[16] = 2;
    h[18] = 183;
    h[20] = 1;
    h[24..32].copy_from_slice(&LOW.to_le_bytes());
    h[32] = 64;
    h[54] = 56;
    h[56] = 2;
    h
}

fn text() -> Segment {
    Segment {
        offset: 0x1000,
        vaddr: LOW,
        file_size: 0x100,
        mem_size: 0x100,
        write: false,
        execute: true,
    }
}

#[test]
fn header_is_validated() {
    let h = parse_header(&header(), MACHINE_AARCH64).unwrap();
    assert_eq!((h.entry, h.phoff, h.phnum), (LOW, 64, 2));
    for (at, value, want) in [
        (0, 0, KernelError::BadFormat),
        (4, 1, KernelError::BadFormat),
        (5, 2, KernelError::BadFormat),
        (16, 3, KernelError::Unsupported),
        (18, 62, KernelError::Unsupported),
        (54, 32, KernelError::BadFormat),
        (56, 200, KernelError::BadFormat),
    ] {
        let mut bad = header();
        bad[at] = value;
        assert_eq!(parse_header(&bad, MACHINE_AARCH64), Err(want), "byte {at}");
    }
}

#[test]
fn program_headers_refuse_writable_code_and_dynamic_linking() {
    let mut p = [0; PHDR_BYTES];
    p[0] = 1;
    p[4] = 5;
    p[40] = 1;
    assert!(parse_phdr(&p).unwrap().unwrap().execute);
    p[4] = 7;
    assert_eq!(parse_phdr(&p), Err(KernelError::BadFormat));
    p[0] = 3;
    assert_eq!(parse_phdr(&p), Err(KernelError::Unsupported));
    p[0] = 4;
    assert_eq!(parse_phdr(&p), Ok(None));
}

#[test]
fn segment_set_is_checked() {
    let t = text();
    assert_eq!(validate(&[t], LOW, LOW, HIGH), Ok(()));
    let bad = |s: &[Segment], entry| validate(s, entry, LOW, HIGH).is_err();
    assert!(bad(&[], LOW));
    assert!(bad(&[t], LOW + 0x200), "entry outside the segment");
    assert!(bad(&[t], LOW + 2), "misaligned entry");
    assert!(
        bad(
            &[Segment {
                vaddr: 0x40080000,
                ..t
            }],
            0x40080000
        ),
        "kernel address"
    );
    assert!(
        bad(
            &[Segment {
                mem_size: 0x20_0000,
                ..t
            }],
            LOW
        ),
        "past the window"
    );
    assert!(
        bad(
            &[Segment {
                mem_size: u64::MAX,
                ..t
            }],
            LOW
        ),
        "overflow"
    );
    assert!(bad(
        &[Segment {
            file_size: 0x200,
            ..t
        }],
        LOW
    ));
    assert!(
        bad(
            &[Segment {
                offset: 0x1010,
                ..t
            }],
            LOW
        ),
        "incongruent"
    );
    let data = Segment {
        offset: 0x2200,
        vaddr: LOW + 0x200,
        execute: false,
        write: true,
        ..t
    };
    assert!(bad(&[t, data], LOW), "shared page");
}
