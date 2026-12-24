//! Radio interfaces: bus transports ([`sdio`], [`pcie`]), modem control framing ([`at`],
//! [`qmi`]) and the Wi-Fi interface ([`wifi`]).
//!
//! These are foundations. No Wi-Fi or modem firmware is loaded, so nothing here can join
//! a network or make a call.

pub mod at;
pub mod pcie;
pub mod qmi;
pub mod sdio;
pub mod wifi;

use crate::error::Result;

/// A byte stream to a modem: a UART, or a shared-memory or USB channel.
pub trait SerialPort {
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
    /// The next received byte, if one is waiting. Never blocks.
    fn read_byte(&mut self) -> Result<Option<u8>>;
}
