//! Maxim MAX17048/MAX17049 fuel gauge. This only reads; it never changes charger or PMIC
//! settings. Charging state is inferred from the gauge's charge-rate register, which the
//! older MAX17040/41 do not have.

use super::{BatteryStatus, ChargeState, FuelGauge};
use crate::drivers::bus::I2c;
use crate::error::{KernelError, Result};

pub const ADDRESS: u8 = 0x36;
const REG_VCELL: u8 = 0x02;
const REG_SOC: u8 = 0x04;
const REG_VERSION: u8 = 0x08;
const REG_CRATE: u8 = 0x16;
/// Rates within this many LSB (0.208 %/h each) of zero count as neither direction.
const IDLE_BAND: i16 = 2;

pub struct Max17048<B: I2c> {
    bus: B,
}

impl<B: I2c> Max17048<B> {
    pub fn new(bus: B) -> Self {
        Max17048 { bus }
    }

    fn read(&mut self, reg: u8) -> Result<u16> {
        let mut v = [0; 2];
        self.bus.write_read(ADDRESS, &[reg], &mut v)?;
        Ok(u16::from_be_bytes(v))
    }

    pub fn probe(&mut self) -> Result<()> {
        if self.read(REG_VERSION)? & 0xfff0 == 0x0010 {
            Ok(())
        } else {
            Err(KernelError::NotFound)
        }
    }
}

impl<B: I2c> FuelGauge for Max17048<B> {
    fn status(&mut self) -> Result<BatteryStatus> {
        let vcell = self.read(REG_VCELL)?;
        if vcell == 0xffff {
            return Err(KernelError::Io); // nothing driving the bus
        }
        let soc = self.read(REG_SOC)?;
        let rate = self.read(REG_CRATE)? as i16;
        let percent = (soc >> 8).min(100) as u8;
        // 78.125 uV per LSB = 5/64 mV.
        let millivolts = vcell as u32 * 5 / 64;
        let state = if percent == 100 && rate >= -IDLE_BAND {
            ChargeState::Full
        } else if rate > IDLE_BAND {
            ChargeState::Charging
        } else if rate < -IDLE_BAND {
            ChargeState::Discharging
        } else {
            ChargeState::Idle
        };
        Ok(BatteryStatus {
            percent,
            millivolts,
            state,
        })
    }
}
