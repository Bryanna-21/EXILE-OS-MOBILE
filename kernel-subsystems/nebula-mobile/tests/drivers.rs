//! Every driver against a software model of its device. A passing test shows the driver
//! follows the register protocol as modelled here; it is not a test on real hardware.

use nebula_core::drivers::bus::{I2c, RegisterIo};
use nebula_core::drivers::net::{SerialPort, at, pcie, qmi, sdio, wifi};
use nebula_core::drivers::power::{ChargeState, FuelGauge, max1704x::Max17048};
use nebula_core::drivers::ring::Ring;
use nebula_core::drivers::storage::{BlockDevice, ramdisk::RamDisk, sdhci::Sdhci, virtio_blk};
use nebula_core::drivers::touch::{
    InputQueue, TouchController, TouchPhase, focaltech::FocalTech, goodix::Goodix,
};
use nebula_core::error::{KernelError, Result};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// An I2C device as a flat register file addressed by `width` bytes.
#[derive(Clone)]
struct FakeI2c {
    regs: Rc<RefCell<HashMap<u16, u8>>>,
    width: usize,
    address: u8,
}

impl FakeI2c {
    fn new(address: u8, width: usize) -> Self {
        FakeI2c {
            regs: Rc::default(),
            width,
            address,
        }
    }
    fn set(&self, at: u16, bytes: &[u8]) {
        for (i, &b) in bytes.iter().enumerate() {
            self.regs.borrow_mut().insert(at + i as u16, b);
        }
    }
    fn get(&self, at: u16) -> u8 {
        *self.regs.borrow().get(&at).unwrap_or(&0)
    }
    fn register(&self, out: &[u8]) -> u16 {
        out[..self.width].iter().fold(0, |a, &b| a << 8 | b as u16)
    }
}

impl I2c for FakeI2c {
    fn write(&mut self, address: u8, bytes: &[u8]) -> Result<()> {
        if address != self.address {
            return Err(KernelError::Nack);
        }
        self.set(self.register(bytes), &bytes[self.width..]);
        Ok(())
    }
    fn write_read(&mut self, address: u8, out: &[u8], input: &mut [u8]) -> Result<()> {
        if address != self.address {
            return Err(KernelError::Nack);
        }
        let at = self.register(out);
        // MAX17048 registers are 16-bit, numbered by even byte offsets.
        for (i, b) in input.iter_mut().enumerate() {
            *b = self.get(at + i as u16);
        }
        Ok(())
    }
}

fn phases(q: &mut InputQueue) -> Vec<(TouchPhase, u8, u16, u16)> {
    std::iter::from_fn(|| q.pop())
        .map(|e| (e.phase, e.contact.id, e.contact.x, e.contact.y))
        .collect()
}

#[test]
fn goodix_reports_down_move_up_and_acknowledges() {
    use TouchPhase::*;
    let bus = FakeI2c::new(0x5d, 2);
    bus.set(0x8140, b"911\0");
    let mut chip = Goodix::new(bus.clone(), 0x5d);
    assert_eq!(chip.probe(), Ok(()));
    let mut q = InputQueue::new();
    assert_eq!(chip.service(&mut q), Ok(0), "no report ready");

    bus.set(0x814e, &[0x82]);
    bus.set(0x814f, &[0, 0x2c, 0x01, 0x90, 0x01, 9, 0, 0]);
    bus.set(0x8157, &[1, 10, 0, 20, 0, 9, 0, 0]);
    assert_eq!(chip.service(&mut q), Ok(2));
    assert_eq!(phases(&mut q), [(Down, 0, 300, 400), (Down, 1, 10, 20)]);
    assert_eq!(bus.get(0x814e), 0, "status must be cleared");

    bus.set(0x814e, &[0x81]);
    bus.set(0x814f, &[0, 0x2d, 0x01, 0x90, 0x01, 9, 0, 0]);
    assert_eq!(chip.service(&mut q), Ok(2));
    assert_eq!(phases(&mut q), [(Up, 1, 10, 20), (Move, 0, 301, 400)]);

    bus.set(0x814e, &[0x80]);
    assert_eq!(chip.service(&mut q), Ok(1));
    assert_eq!(phases(&mut q), [(Up, 0, 301, 400)]);

    bus.set(0x814e, &[0x8f]); // 15 contacts is impossible
    assert_eq!(chip.service(&mut q), Err(KernelError::Protocol));
    assert_eq!(Goodix::new(bus, 0x14).probe(), Err(KernelError::Nack));
}

#[test]
fn focaltech_decodes_points_and_lift_events() {
    use TouchPhase::*;
    let bus = FakeI2c::new(0x38, 1);
    bus.set(0xa8, &[0x11]);
    let mut chip = FocalTech::new(bus.clone());
    assert_eq!(chip.probe(), Ok(()));
    let mut q = InputQueue::new();
    bus.set(0x02, &[1]);
    bus.set(0x03, &[0x81, 0x02, 0x31, 0x04, 0, 0]); // contact, id 3
    assert_eq!(chip.service(&mut q), Ok(1));
    assert_eq!(phases(&mut q), [(Down, 3, 0x102, 0x104)]);
    bus.set(0x03, &[0x41]); // same point, lift-off flag
    assert_eq!(chip.service(&mut q), Ok(1));
    assert_eq!(phases(&mut q), [(Up, 3, 0x102, 0x104)]);
}

#[test]
fn full_ring_keeps_the_newest_entries() {
    let mut r: Ring<u32, 3> = Ring::new();
    (1..=5).for_each(|i| r.push(i));
    assert_eq!((r.len(), r.dropped()), (3, 2));
    assert_eq!(
        std::iter::from_fn(|| r.pop()).collect::<Vec<_>>(),
        [3, 4, 5]
    );
}

#[test]
fn fuel_gauge_converts_units_and_infers_state() {
    let bus = FakeI2c::new(0x36, 1);
    bus.set(0x08, &[0x00, 0x12]);
    let mut gauge = Max17048::new(bus.clone());
    assert_eq!(gauge.probe(), Ok(()));
    bus.set(0x02, &0xc000u16.to_be_bytes()); // 49152 * 78.125 uV = 3.84 V
    bus.set(0x04, &[57, 128]);
    for (rate, state) in [
        (10i16, ChargeState::Charging),
        (-10, ChargeState::Discharging),
        (0, ChargeState::Idle),
    ] {
        bus.set(0x16, &rate.to_be_bytes());
        let s = gauge.status().unwrap();
        assert_eq!((s.percent, s.millivolts, s.state), (57, 3840, state));
    }
    bus.set(0x04, &[104, 0]);
    let s = gauge.status().unwrap();
    assert_eq!((s.percent, s.state), (100, ChargeState::Full));
    bus.set(0x02, &[0xff, 0xff]);
    assert_eq!(gauge.status(), Err(KernelError::Io));
}

/// A minimal SD host: one block in flight, status bits set as the real one would.
struct FakeSdhci {
    disk: Rc<RefCell<Vec<u8>>>,
    regs: HashMap<usize, u32>,
    status: u32,
    at: usize,
    left: usize,
    fail: bool,
}

impl RegisterIo for FakeSdhci {
    fn read32(&mut self, offset: usize) -> u32 {
        match offset {
            0x24 => 0,
            0x30 => self.status,
            0x20 => {
                let d = self.disk.borrow();
                let w = u32::from_le_bytes(d[self.at..self.at + 4].try_into().unwrap());
                self.at += 4;
                self.left -= 4;
                if self.left == 0 {
                    self.status |= 1 << 1;
                }
                w
            }
            _ => *self.regs.get(&offset).unwrap_or(&0),
        }
    }
    fn write32(&mut self, offset: usize, value: u32) {
        match offset {
            0x30 => self.status &= !value,
            0x20 => {
                self.disk.borrow_mut()[self.at..self.at + 4].copy_from_slice(&value.to_le_bytes());
                self.at += 4;
                self.left -= 4;
                if self.left == 0 {
                    self.status |= 1 << 1;
                }
            }
            0x0c => {
                assert_eq!(self.regs[&0x04], 1 << 16 | 512);
                if self.fail {
                    self.status = 1 << 15 | 1 << 16;
                    return;
                }
                let index = value >> 24;
                assert_eq!(value >> 16 & 0x3f, 0x3a);
                assert_eq!(index == 17, value & 0x10 != 0, "direction bit");
                self.at = self.regs[&0x08] as usize * 512;
                self.left = 512;
                self.status |= 1 | if index == 17 { 1 << 5 } else { 1 << 4 };
            }
            _ => {
                self.regs.insert(offset, value);
            }
        }
    }
}

#[test]
fn sdhci_moves_sectors_and_reports_errors() {
    let disk = Rc::new(RefCell::new(vec![0u8; 8 * 512]));
    let host = |fail| FakeSdhci {
        disk: disk.clone(),
        regs: HashMap::new(),
        status: 0,
        at: 0,
        left: 0,
        fail,
    };
    let mut dev = Sdhci::new(host(false), 8);
    let data: Vec<u8> = (0..1024).map(|i| (i * 7) as u8).collect();
    dev.write(3, &data).unwrap();
    assert_eq!(&disk.borrow()[3 * 512..5 * 512], &data[..]);
    let mut back = vec![0; 1024];
    dev.read(3, &mut back).unwrap();
    assert_eq!(back, data);
    assert_eq!(dev.read(8, &mut back), Err(KernelError::InvalidArgument));
    assert_eq!(
        dev.read(0, &mut back[..100]),
        Err(KernelError::InvalidArgument)
    );
    assert_eq!(
        Sdhci::new(host(true), 8).read(0, &mut back),
        Err(KernelError::Io)
    );
}

/// A virtio-mmio block device that services the queue when notified.
struct FakeVirtio {
    disk: Vec<u8>,
    regs: HashMap<usize, u32>,
    seen: u16,
    features: u32,
}

impl FakeVirtio {
    fn new(sectors: usize, features: u32) -> Self {
        FakeVirtio {
            disk: vec![0; sectors * 512],
            regs: HashMap::new(),
            seen: 0,
            features,
        }
    }
    fn address(&self, low: usize) -> usize {
        (self.regs[&low] as u64 | (self.regs[&(low + 4)] as u64) << 32) as usize
    }
    fn run(&mut self) {
        // SAFETY: the driver handed us the addresses of its live queue memory.
        unsafe {
            let desc = self.address(0x80) as *const virtio_blk::Desc;
            let avail = self.address(0x90) as *const virtio_blk::Avail;
            let used = self.address(0xa0) as *mut virtio_blk::Used;
            while self.seen != (*avail).idx {
                let head = *desc.add((*avail).ring[self.seen as usize % 8] as usize);
                let header = head.addr as *const virtio_blk::Header;
                let (kind, sector) = ((*header).kind, (*header).sector as usize);
                let mut next = *desc.add(head.next as usize);
                if kind != 4 {
                    let at = sector * 512;
                    let data = next.addr as *mut u8;
                    for i in 0..next.len as usize {
                        if kind == 0 {
                            assert_ne!(next.flags & 2, 0);
                            data.add(i).write_volatile(self.disk[at + i]);
                        } else {
                            self.disk[at + i] = data.add(i).read_volatile();
                        }
                    }
                    next = *desc.add(next.next as usize);
                }
                (next.addr as *mut u8).write_volatile(0);
                self.seen = self.seen.wrapping_add(1);
                (&raw mut (*used).idx).write_volatile(self.seen);
            }
        }
    }
}

impl RegisterIo for FakeVirtio {
    fn read32(&mut self, offset: usize) -> u32 {
        match offset {
            0x000 => 0x7472_6976,
            0x004 => 2,
            0x008 => 2,
            0x010 if self.regs.get(&0x14) == Some(&1) => 1,
            0x010 => self.features,
            0x034 => 16,
            0x100 => (self.disk.len() / 512) as u32,
            0x104 => 0,
            _ => *self.regs.get(&offset).unwrap_or(&0),
        }
    }
    fn write32(&mut self, offset: usize, value: u32) {
        self.regs.insert(offset, value);
        if offset == 0x050 {
            self.run();
        }
    }
}

fn queue_memory() -> &'static mut virtio_blk::QueueMemory {
    Box::leak(Box::new(virtio_blk::QueueMemory::ZERO))
}

#[test]
fn virtio_blk_round_trips_through_its_queue() {
    let mut dev = virtio_blk::VirtioBlk::new(FakeVirtio::new(64, 1 << 9), queue_memory()).unwrap();
    assert_eq!(dev.sector_count(), 64);
    // More requests than the ring has entries, so the indices wrap.
    for lba in 0..40u64 {
        let data = [lba as u8 ^ 0x5a; 512];
        dev.write(lba, &data).unwrap();
        let mut back = [0; 512];
        dev.read(lba, &mut back).unwrap();
        assert_eq!(back, data);
    }
    dev.flush().unwrap();
    let mut ro = virtio_blk::VirtioBlk::new(FakeVirtio::new(8, 1 << 5), queue_memory()).unwrap();
    assert_eq!(ro.write(0, &[0; 512]), Err(KernelError::PermissionDenied));
}

#[test]
fn ramdisk_checks_bounds() {
    let mut bytes = vec![0; 1024];
    let mut d = RamDisk::new(&mut bytes);
    assert!(d.write(1, &[1; 512]).is_ok());
    assert!(d.write(2, &[1; 512]).is_err());
    assert!(d.read(u64::MAX, &mut [0; 512]).is_err());
}

struct FakePort {
    rx: VecDeque<u8>,
    tx: Vec<u8>,
}

impl SerialPort for FakePort {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.tx.extend_from_slice(bytes);
        Ok(())
    }
    fn read_byte(&mut self) -> Result<Option<u8>> {
        Ok(self.rx.pop_front())
    }
}

#[test]
fn at_commands_collect_lines_and_refuse_injection() {
    let port = |reply: &str| FakePort {
        rx: reply.bytes().collect(),
        tx: Vec::new(),
    };
    let mut p = port("AT+CSQ\r\r\n+CSQ: 20,99\r\n\r\nOK\r\n");
    let mut lines = Vec::new();
    at::execute(&mut p, "AT+CSQ", 10, |l| lines.push(l.to_string())).unwrap();
    assert_eq!(p.tx, b"AT+CSQ\r");
    assert_eq!(lines, ["+CSQ: 20,99"]);
    assert_eq!(
        at::execute(&mut port("+CME ERROR: 10\r\n"), "AT+CPIN?", 10, |_| {}),
        Err(KernelError::Io)
    );
    assert_eq!(
        at::execute(&mut port(""), "AT", 10, |_| {}),
        Err(KernelError::Timeout)
    );
    let mut p = port("OK\r\n");
    assert_eq!(
        at::execute(&mut p, "AT\rATD123;", 10, |_| {}),
        Err(KernelError::InvalidArgument)
    );
    assert!(p.tx.is_empty());
    assert_eq!(
        at::classify("+CMS ERROR: 500"),
        at::Response::DeviceError(500)
    );
}

#[test]
fn qmi_frames_round_trip_and_reject_bad_lengths() {
    for (service, txn) in [(qmi::SERVICE_CTL, 7u16), (2, 0x1234)] {
        let header = qmi::Header {
            service,
            client: 1,
            flags: 0,
            transaction: txn,
            message: 0x20,
        };
        let tlvs = [
            qmi::Tlv {
                kind: 1,
                value: &[2, 3],
            },
            qmi::Tlv {
                kind: 0x10,
                value: b"apn",
            },
        ];
        let mut buf = [0; 64];
        let n = qmi::encode(header, &tlvs, &mut buf).unwrap();
        let m = qmi::parse(&buf[..n]).unwrap();
        assert_eq!(m.header, header);
        assert_eq!(m.tlv(0x10), Some(&b"apn"[..]));
        assert_eq!(m.tlv(9), None);
        for cut in 0..n {
            assert!(qmi::parse(&buf[..cut]).is_err(), "prefix {cut}");
        }
        assert!(qmi::encode(header, &tlvs, &mut buf[..8]).is_err());
    }
}

struct FakeSdio {
    regs: [u8; 16],
}

impl sdio::SdioHost for FakeSdio {
    fn cmd52(&mut self, arg: u32) -> Result<u32> {
        let at = (arg >> 9 & 0x1ffff) as usize;
        if arg >> 31 == 1 {
            self.regs[at] = arg as u8;
            if at == 2 {
                self.regs[3] = arg as u8; // function ready as soon as enabled
            }
        }
        Ok(self.regs[at] as u32)
    }
    fn cmd53_read(&mut self, _: u32, into: &mut [u8]) -> Result<u32> {
        into.fill(7);
        Ok(0)
    }
    fn cmd53_write(&mut self, _: u32, _: &[u8]) -> Result<u32> {
        Ok(0x80 << 8)
    }
}

#[test]
fn sdio_arguments_and_wifi_stub() {
    assert_eq!(
        sdio::cmd52_argument(true, 1, 0x1234, 0xab),
        Ok(1 << 31 | 1 << 28 | 0x1234 << 9 | 0xab)
    );
    assert_eq!(
        sdio::cmd53_argument(false, 2, 0, 512),
        Ok(2 << 28 | 1 << 26)
    );
    assert!(sdio::cmd53_argument(false, 8, 0, 1).is_err());
    let mut card = sdio::SdioCard::new(FakeSdio { regs: [0; 16] });
    let mut b = [0; 4];
    card.read(1, 0, &mut b).unwrap();
    assert_eq!(b, [7; 4]);
    assert_eq!(card.write(1, 0, &b), Err(KernelError::Io));
    use wifi::WifiDevice;
    let mut w = wifi::SdioWifi::new(FakeSdio { regs: [0; 16] });
    assert_eq!(w.start(), Ok(()));
    assert_eq!(w.connect(b"net", b"pw"), Err(KernelError::Unsupported));
}

struct FakeEcam(HashMap<usize, u32>);

impl RegisterIo for FakeEcam {
    fn read32(&mut self, offset: usize) -> u32 {
        *self.0.get(&offset).unwrap_or(&u32::MAX)
    }
    fn write32(&mut self, offset: usize, value: u32) {
        self.0.insert(offset, value);
    }
}

#[test]
fn pcie_enumerates_and_enables() {
    let at = |d, r| pcie::ecam_offset(0, d, 0, r);
    let mut io = FakeEcam(HashMap::from([
        (at(3, 0x00), 0x1103_17cb),
        (at(3, 0x04), 0xffff_0000),
        (at(3, 0x08), 0x0280_0001),
        (at(3, 0x0c), 0),
        (at(3, 0x10), 0x2000_0004),
        (at(3, 0x14), 0x1),
    ]));
    let mut found = [pcie::Function::default(); 4];
    assert_eq!(pcie::enumerate(&mut io, 0, &mut found), Ok(1));
    assert_eq!((found[0].vendor, found[0].class), (0x17cb, 0x0280));
    assert_eq!(pcie::enable(&mut io, &found[0]), Ok(0x1_2000_0000));
    assert_eq!(io.0[&at(3, 0x04)], 0x6);
}
