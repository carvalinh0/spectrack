//! The motherboard's Super I/O chip: its environment controller reads the
//! board's temperature probes and fan tachometers. Only ITE chips for now,
//! as on the Gigabyte boards; Nuvoton chips bank their registers per model
//! and none can be tested here. Which probe sits where (VRM, chipset,
//! socket) depends on the board's wiring, so values are listed by number.
//!
//! Register addresses and conversions follow LibreHardwareMonitor's
//! `IT87XX.cs` and Linux's `it87` driver, which agree on them.

use crate::reading::{Component, Metric, Reading, Support, Value};

/// ITE chips answer this ID prefix in configuration registers 0x20-0x21.
const ITE_FAMILY: std::ops::RangeInclusive<u16> = 0x8600..=0x87FF;
/// The environment controller's logical device.
pub const ITE_ENVIRONMENT_DEVICE: u8 = 0x04;
/// Temperatures 1 to 6, one signed byte each in °C. Chips with three
/// probes read the others as not connected.
pub const TEMPERATURE_REGISTERS: [u8; 6] = [0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x2E];
/// Fans 1 to 5: the low and high byte of each 16-bit tachometer count.
pub const FAN_REGISTERS: [(u8, u8); 5] = [
    (0x0D, 0x18),
    (0x0E, 0x19),
    (0x0F, 0x1A),
    (0x80, 0x81),
    (0x82, 0x83),
];
/// RPM is this over twice the count (two pulses per turn).
const FAN_CLOCK: u32 = 1_350_000;
/// Counts at or below this are noise from a fan input left open.
const FAN_NOISE: u16 = 0x3F;

pub fn is_ite(chip: u16) -> bool {
    ITE_FAMILY.contains(&chip)
}

/// What the platform read: the chip's ID and the raw registers, `None`
/// where a read failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoardSample {
    pub chip: u16,
    pub temperatures: Vec<Option<u8>>,
    pub fans: Vec<Option<(u8, u8)>>,
}

/// Such as "ITE IT8689E": ITE names its chips by ID, with a suffix that
/// is not in the ID; "E" is the one on desktop boards.
pub fn chip_name(chip: u16) -> String {
    format!("ITE IT{chip:04X}E")
}

/// `sample` is `Err` when the chip cannot be read and why.
pub fn readings(component: Component, sample: Result<&BoardSample, Support>) -> Vec<Reading> {
    let (support, values) = match sample {
        Ok(sample) => (Support::Yes, Some(decode(sample))),
        Err(support) => (support, None),
    };
    let (temperatures, fans) = values.unzip();
    [
        (Metric::BoardTemperatures, temperatures),
        (Metric::FanRpm, fans),
    ]
    .into_iter()
    .map(|(metric, value)| Reading {
        component,
        metric,
        support,
        value: value.map(Value::List),
        history: Vec::new(),
    })
    .collect()
}

/// Probes not connected read -128 or 127; fans not connected read a full
/// count.
fn decode(sample: &BoardSample) -> (Vec<f32>, Vec<f32>) {
    let temperatures = sample
        .temperatures
        .iter()
        .flatten()
        .map(|&raw| raw as i8)
        .filter(|celsius| (1..i8::MAX).contains(celsius))
        .map(f32::from)
        .collect();
    let fans = sample
        .fans
        .iter()
        .flatten()
        .map(|&(low, high)| u16::from_le_bytes([low, high]))
        .filter(|&count| count > FAN_NOISE && count < u16::MAX)
        .map(|count| (FAN_CLOCK / (2 * u32::from(count))) as f32)
        .collect();
    (temperatures, fans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const BOARD: Component = Component::first(Kind::Board);

    fn sample() -> BoardSample {
        BoardSample {
            chip: 0x8689,
            // Two probes, one open (-128), a reading lost, one at 127.
            temperatures: vec![Some(41), Some(55), Some(0x80), None, Some(0x7F), Some(33)],
            fans: vec![
                Some((0x2A, 0x02)),
                Some((0xFF, 0xFF)),
                Some((0x10, 0x00)),
                None,
                Some((0xA0, 0x01)),
            ],
        }
    }

    #[test]
    fn connected_probes_and_fans_are_listed_in_order() {
        let r = readings(BOARD, Ok(&sample()));
        assert_eq!(r[0].metric, Metric::BoardTemperatures);
        assert_eq!(r[0].value, Some(Value::List(vec![41.0, 55.0, 33.0])));
        // 0x022A = 554 counts: 1218 RPM; 0x01A0 = 416: 1622 RPM.
        assert_eq!(r[1].metric, Metric::FanRpm);
        assert_eq!(r[1].value, Some(Value::List(vec![1218.0, 1622.0])));
        assert!(r.iter().all(|r| r.support == Support::Yes));
    }

    #[test]
    fn without_the_chip_both_say_why() {
        let r = readings(BOARD, Err(Support::NeedsPawnIo));
        assert!(
            r.iter()
                .all(|r| r.support == Support::NeedsPawnIo && r.value.is_none())
        );
    }

    #[test]
    fn ite_chips_are_told_from_others_and_named() {
        assert!(is_ite(0x8689) && is_ite(0x8792));
        // Nuvoton's NCT6799D and an empty bus.
        assert!(!is_ite(0xD802) && !is_ite(0xFFFF));
        assert_eq!(chip_name(0x8689), "ITE IT8689E");
    }
}
