//! Memory modules' temperatures from the SPD hub of DDR5 modules (JEDEC
//! SPD5118), read over the SMBus. Only reads, and only at the addresses
//! JEDEC gives SPD hubs: a write in the wrong place can corrupt a module's
//! SPD. Register layout and conversion follow Linux's `spd5118` driver.

use crate::reading::{Component, Metric, Reading, Support, Value};

/// SPD hubs answer at 0x50 plus the module's slot, 0 to 7.
pub const SPD_ADDRESSES: std::ops::RangeInclusive<u8> = 0x50..=0x57;
/// MR0 and MR1 name the device type; an SPD5118 hub reads 0x51, 0x18.
pub const TYPE_REGISTERS: [u8; 2] = [0x00, 0x01];
const SPD5118: [u8; 2] = [0x51, 0x18];
/// MR49 and MR50: the temperature's low and high byte.
pub const TEMPERATURE_REGISTERS: [u8; 2] = [0x31, 0x32];
/// The temperature is bits 12:2 of the word, signed, in quarter degrees.
const DEGREES_PER_STEP: f32 = 0.25;
const SIGN_BIT: u16 = 1 << 10;

pub fn is_spd_hub(device_type: [u8; 2]) -> bool {
    device_type == SPD5118
}

/// The temperature in °C of MR49 and MR50 as read.
pub fn celsius([low, high]: [u8; 2]) -> f32 {
    let steps = (u16::from_le_bytes([low, high]) >> 2) & 0x7FF;
    let signed = match steps & SIGN_BIT {
        0 => i32::from(steps),
        _ => i32::from(steps) - 2 * i32::from(SIGN_BIT),
    };
    signed as f32 * DEGREES_PER_STEP
}

/// One entry per module found, `None` where this read failed; `Err` says
/// why no module can be read.
pub fn reading(component: Component, modules: Result<&[Option<[u8; 2]>], Support>) -> Reading {
    let (support, value) = match modules {
        Ok([]) => (Support::Unsupported, None),
        Ok(modules) => (
            Support::Yes,
            Some(Value::List(
                modules.iter().flatten().map(|&raw| celsius(raw)).collect(),
            )),
        ),
        Err(support) => (support, None),
    };
    Reading {
        component,
        metric: Metric::DimmTemperatures,
        support,
        value,
        history: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const RAM: Component = Component::first(Kind::Memory);

    #[test]
    fn the_hub_is_told_by_its_device_type() {
        assert!(is_spd_hub([0x51, 0x18]));
        // A DDR4 module's SPD EEPROM, and no device.
        assert!(!is_spd_hub([0x23, 0x10]) && !is_spd_hub([0xFF, 0xFF]));
    }

    #[test]
    fn temperatures_are_quarter_degrees_with_a_sign() {
        // 0x0174 >> 2 = 93 steps: 23.25 °C.
        assert_eq!(celsius([0x74, 0x01]), 23.25);
        // 0x02C0 >> 2 = 176 steps: 44 °C.
        assert_eq!(celsius([0xC0, 0x02]), 44.0);
        // Bits above 12 are flags, not temperature.
        assert_eq!(celsius([0xC0, 0xE2]), 44.0);
        // 0x1FFC >> 2 = 0x7FF: -1 step.
        assert_eq!(celsius([0xFC, 0x1F]), -0.25);
    }

    #[test]
    fn each_module_found_is_listed_and_none_found_is_unsupported() {
        let modules = [Some([0xC0, 0x02]), None, Some([0x74, 0x01])];
        let r = reading(RAM, Ok(&modules));
        assert_eq!(r.value, Some(Value::List(vec![44.0, 23.25])));
        assert_eq!(r.support, Support::Yes);
        assert_eq!(reading(RAM, Ok(&[])).support, Support::Unsupported);
        assert_eq!(
            reading(RAM, Err(Support::NeedsPawnIo)).support,
            Support::NeedsPawnIo
        );
    }
}
