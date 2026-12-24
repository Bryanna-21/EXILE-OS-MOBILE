//! Battery state.

pub mod max1704x;

use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeState {
    Charging,
    Discharging,
    Full,
    /// Not measurably charging or discharging.
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryStatus {
    pub percent: u8,
    pub millivolts: u32,
    pub state: ChargeState,
}

pub trait FuelGauge {
    fn status(&mut self) -> Result<BatteryStatus>;
}
