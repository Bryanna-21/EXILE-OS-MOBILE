//! Polled transmit-only console drivers. Generic over register access so the exact
//! register sequences can be tested on the host. All waits are bounded.
//! None of them sets baud rate or clocks: the bootloader must have done that.
use crate::fdt::UartKind;

pub trait Mmio {
    fn read(&mut self, offset: usize) -> u32;
    fn write(&mut self, offset: usize, value: u32);
}

const SPINS: u32 = 200_000;

fn wait(mut ready: impl FnMut() -> bool) {
    for _ in 0..SPINS {
        if ready() {
            return;
        }
    }
}

// ARM PL011.
const PL011_DR: usize = 0x00;
const PL011_FR: usize = 0x18;
const PL011_CR: usize = 0x30;

// Qualcomm UARTDM, offsets as in Linux drivers/tty/serial/msm_serial.c.
const DM_SR: usize = 0x08;
const DM_CR: usize = 0x10;
const DM_ISR: usize = 0x14;
const DM_NCF_TX: usize = 0x40;
const DM_TF: usize = 0x70;

// Qualcomm GENI, offsets as in Linux include/linux/soc/qcom/geni-se.h.
const GENI_STATUS: usize = 0x40;
const GENI_TX_TRANS_LEN: usize = 0x270;
const GENI_M_CMD0: usize = 0x600;
const GENI_M_IRQ_STATUS: usize = 0x610;
const GENI_M_IRQ_CLEAR: usize = 0x618;
const GENI_TX_FIFO: usize = 0x700;

pub fn put(kind: UartKind, m: &mut impl Mmio, byte: u8) {
    match kind {
        UartKind::Pl011 => {
            let cr = m.read(PL011_CR);
            if cr & 1 == 0 {
                m.write(PL011_CR, 0x301); // UARTEN | TXE | RXE
            }
            wait(|| m.read(PL011_FR) & (1 << 5) == 0);
            m.write(PL011_DR, byte as u32);
        }
        UartKind::UartDm => {
            wait(|| m.read(DM_SR) & (1 << 3) != 0 || m.read(DM_ISR) & (1 << 7) != 0);
            m.write(DM_CR, 3 << 8); // reset TX_READY
            m.write(DM_NCF_TX, 1);
            let _ = m.read(DM_NCF_TX);
            wait(|| m.read(DM_SR) & (1 << 2) != 0);
            m.write(DM_TF, byte as u32);
        }
        UartKind::Geni => {
            wait(|| m.read(GENI_STATUS) & 1 == 0); // no main command in flight
            m.write(GENI_M_IRQ_CLEAR, 1);
            m.write(GENI_TX_TRANS_LEN, 1);
            m.write(GENI_M_CMD0, 1 << 27); // UART_START_TX
            m.write(GENI_TX_FIFO, byte as u32);
            wait(|| m.read(GENI_M_IRQ_STATUS) & 1 != 0);
            m.write(GENI_M_IRQ_CLEAR, 1);
        }
    }
}
