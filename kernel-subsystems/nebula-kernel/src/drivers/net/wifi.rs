//! The Wi-Fi interface the rest of the system would use, with an SDIO bring-up stub.

use super::sdio::{SdioCard, SdioHost};
use crate::error::{KernelError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessPoint {
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub bssid: [u8; 6],
    pub rssi_dbm: i8,
}

pub trait WifiDevice {
    fn start(&mut self) -> Result<()>;
    fn scan(&mut self, found: &mut [AccessPoint]) -> Result<usize>;
    fn connect(&mut self, ssid: &[u8], passphrase: &[u8]) -> Result<()>;
    fn send(&mut self, frame: &[u8]) -> Result<()>;
    fn receive(&mut self, frame: &mut [u8]) -> Result<usize>;
}

/// Gets as far as powering the chip's data function. Everything after that needs the chip
/// vendor's firmware and protocol, and returns `Unsupported`.
pub struct SdioWifi<H: SdioHost> {
    card: SdioCard<H>,
}

impl<H: SdioHost> SdioWifi<H> {
    pub fn new(host: H) -> Self {
        SdioWifi {
            card: SdioCard::new(host),
        }
    }
}

impl<H: SdioHost> WifiDevice for SdioWifi<H> {
    fn start(&mut self) -> Result<()> {
        self.card.enable_function(1, 1000)
    }
    fn scan(&mut self, _found: &mut [AccessPoint]) -> Result<usize> {
        Err(KernelError::Unsupported)
    }
    fn connect(&mut self, _ssid: &[u8], _passphrase: &[u8]) -> Result<()> {
        Err(KernelError::Unsupported)
    }
    fn send(&mut self, _frame: &[u8]) -> Result<()> {
        Err(KernelError::Unsupported)
    }
    fn receive(&mut self, _frame: &mut [u8]) -> Result<usize> {
        Err(KernelError::Unsupported)
    }
}
