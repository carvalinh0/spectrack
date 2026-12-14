//! Storage drives, as Windows' storage drivers report them: the drive's
//! name and the temperatures its own sensors give, NVMe and SMART alike.

use crate::reading::{Component, Metric, Reading, Support, Value};

/// Readings outside this range are a sensor the drive lists but does not
/// implement: NVMe reports such a sensor as 0 K, which Windows hands over as
/// -273 °C. The bounds are wider than any drive's operating range (JEDEC and
/// NVMe drives throttle near 70 to 85 °C).
const PLAUSIBLE_CELSIUS: std::ops::RangeInclusive<i16> = -40..=150;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskSample {
    /// The drive's model, such as "WDC WDS960G2G0C-00AJM0".
    pub name: String,
    /// Windows' disk number, as in `\\.\PhysicalDrive1`.
    pub number: u32,
    /// In °C, the drive's main sensor first (NVMe's composite). `None` when
    /// the drive or the bridge in front of it, such as a USB enclosure,
    /// does not report temperatures.
    pub temperatures: Option<Vec<i16>>,
}

pub fn readings(component: Component, sample: &DiskSample) -> Vec<Reading> {
    let (support, value) = match &sample.temperatures {
        None => (Support::Unsupported, None),
        Some(temperatures) => (
            Support::Yes,
            temperatures
                .iter()
                .find(|t| PLAUSIBLE_CELSIUS.contains(t))
                .map(|&t| Value::Number(f32::from(t))),
        ),
    };
    vec![Reading {
        component,
        metric: Metric::Temperature,
        support,
        value,
        history: Vec::new(),
    }]
}

/// Each sensor's temperature in °C from the bytes of a
/// `STORAGE_TEMPERATURE_DATA_DESCRIPTOR`: a count at byte 12, then 16-byte
/// entries from byte 24, each with its temperature at byte 2. Entries the
/// buffer does not hold are left out.
pub fn temperatures_from_descriptor(bytes: &[u8]) -> Vec<i16> {
    const COUNT: usize = 12;
    const FIRST: usize = 24;
    const ENTRY: usize = 16;
    const TEMPERATURE: usize = 2;
    let Some(count) = bytes.get(COUNT..COUNT + 2) else {
        return Vec::new();
    };
    let count = usize::from(u16::from_le_bytes([count[0], count[1]]));
    (0..count)
        .map_while(|entry| {
            let at = FIRST + entry * ENTRY + TEMPERATURE;
            let t = bytes.get(at..at + 2)?;
            Some(i16::from_le_bytes([t[0], t[1]]))
        })
        .collect()
}

/// Each sensor's temperature in °C from the bytes of a
/// `STORAGE_PROTOCOL_DATA_DESCRIPTOR` holding the NVMe SMART / Health log
/// (log page 2). The log starts at byte 8 plus the offset at byte 24. In
/// it, the composite temperature is at byte 1 and sensors 1 to 8 from byte
/// 200, all in kelvin; a sensor the drive lacks reads 0 K.
///
/// Some drives, such as the Kingston FURY Renegade (SFYRS1000G), fail the
/// generic temperature query with an I/O error but answer this log.
pub fn temperatures_from_nvme_log(bytes: &[u8]) -> Vec<i16> {
    const DATA_OFFSET: usize = 24;
    const DATA_BASE: usize = 8;
    const COMPOSITE: usize = 1;
    const SENSORS: usize = 200;
    let word = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    let Some(offset) = bytes.get(DATA_OFFSET..DATA_OFFSET + 4) else {
        return Vec::new();
    };
    let log = DATA_BASE + u32::from_le_bytes([offset[0], offset[1], offset[2], offset[3]]) as usize;
    std::iter::once(log + COMPOSITE)
        .chain((0..8).map(|sensor| log + SENSORS + 2 * sensor))
        .map_while(word)
        .map(|kelvin| i16::try_from(i32::from(kelvin) - 273).unwrap_or(i16::MAX))
        .collect()
}

/// The vendor and product from the bytes of a `STORAGE_DEVICE_DESCRIPTOR`:
/// their offsets are at bytes 12 and 16, each to a null-terminated ASCII
/// string, and 0 where the drive gives none. NVMe drives put the vendor in
/// the product and leave the vendor empty.
pub fn model_from_descriptor(bytes: &[u8]) -> String {
    let text_at = |field: usize| -> Option<String> {
        let offset = bytes.get(field..field + 4)?;
        let offset = u32::from_le_bytes([offset[0], offset[1], offset[2], offset[3]]) as usize;
        if offset == 0 {
            return None;
        }
        let text = bytes.get(offset..)?;
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = String::from_utf8_lossy(&text[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    };
    [text_at(12), text_at(16)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const DISK: Component = Component::first(Kind::Disk);

    fn temperature(temperatures: Option<Vec<i16>>) -> (Support, Option<Value>) {
        let sample = DiskSample {
            name: "WDC WDS960G2G0C-00AJM0".into(),
            number: 0,
            temperatures,
        };
        let reading = readings(DISK, &sample).remove(0);
        assert_eq!(reading.metric, Metric::Temperature);
        (reading.support, reading.value)
    }

    #[test]
    fn the_main_sensor_is_the_drive_temperature() {
        assert_eq!(
            temperature(Some(vec![41, 52, 38])),
            (Support::Yes, Some(Value::Number(41.0)))
        );
    }

    #[test]
    fn sensors_listed_but_not_implemented_are_skipped() {
        assert_eq!(
            temperature(Some(vec![-273, 47])),
            (Support::Yes, Some(Value::Number(47.0)))
        );
        assert_eq!(temperature(Some(vec![-273])), (Support::Yes, None));
        assert_eq!(temperature(Some(Vec::new())), (Support::Yes, None));
    }

    #[test]
    fn a_drive_without_temperatures_is_unsupported() {
        assert_eq!(temperature(None), (Support::Unsupported, None));
    }

    /// A temperature descriptor with `temperatures`, laid out as Windows
    /// writes it.
    fn temperature_descriptor(temperatures: &[i16]) -> Vec<u8> {
        let mut bytes = vec![0u8; 24 + 16 * temperatures.len()];
        bytes[12..14].copy_from_slice(&(temperatures.len() as u16).to_le_bytes());
        for (entry, t) in temperatures.iter().enumerate() {
            let at = 24 + entry * 16;
            bytes[at..at + 2].copy_from_slice(&(entry as u16).to_le_bytes());
            bytes[at + 2..at + 4].copy_from_slice(&t.to_le_bytes());
            bytes[at + 4..at + 6].copy_from_slice(&84i16.to_le_bytes());
        }
        bytes
    }

    /// Answered by the WD SN580 (WDS960G2G0C) here on 2026-12-14: one
    /// sensor at 34 °C, warning at 80 °C, critical at 85 °C.
    const WD_TEMPERATURE_DESCRIPTOR: [u8; 40] = [
        0x28, 0, 0, 0, 0x28, 0, 0, 0, 0x55, 0, 0x50, 0, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0x22, 0, 0x50, 0, 0xfb, 0xff, 1, 1, 1, 0, 0, 0, 0, 0,
    ];

    #[test]
    fn a_recorded_descriptor_gives_its_sensor() {
        assert_eq!(
            temperatures_from_descriptor(&WD_TEMPERATURE_DESCRIPTOR),
            [34]
        );
    }

    /// The first 48 bytes of the answer to the NVMe log query on both
    /// drives here: the log follows at byte 8 + 40.
    const NVME_HEADER: [u8; 48] = [
        0x30, 0, 0, 0, 0x30, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0x28, 0, 0,
        0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];

    /// The header, then a 512-byte log with the recorded bytes 0..8 and
    /// 200..204 of the Kingston SFYRS1000G here on 2026-12-14.
    fn kingston_log() -> Vec<u8> {
        let mut bytes = NVME_HEADER.to_vec();
        let mut log = [0u8; 512];
        log[..8].copy_from_slice(&[0x00, 0x2e, 0x01, 0x64, 0x0a, 0x04, 0x00, 0x00]);
        log[200..204].copy_from_slice(&[0x00, 0x00, 0x43, 0x01]);
        bytes.extend(log);
        bytes
    }

    #[test]
    fn the_nvme_log_gives_the_composite_then_each_sensor_in_celsius() {
        let temperatures = temperatures_from_nvme_log(&kingston_log());
        // 302 K composite, sensor 1 absent (0 K), sensor 2 at 323 K.
        assert_eq!(
            temperatures,
            [29, -273, 50, -273, -273, -273, -273, -273, -273]
        );
        let reading = temperature(Some(temperatures));
        assert_eq!(reading, (Support::Yes, Some(Value::Number(29.0))));
    }

    #[test]
    fn a_short_nvme_answer_keeps_what_it_holds() {
        let bytes = kingston_log();
        assert_eq!(temperatures_from_nvme_log(&bytes[..51]), [29]);
        assert_eq!(temperatures_from_nvme_log(&bytes[..20]), [0i16; 0]);
    }

    #[test]
    fn temperatures_are_read_from_each_entry_of_the_descriptor() {
        let bytes = temperature_descriptor(&[41, -273, 38]);
        assert_eq!(temperatures_from_descriptor(&bytes), [41, -273, 38]);
    }

    #[test]
    fn a_count_past_the_buffer_keeps_only_whole_entries() {
        let mut bytes = temperature_descriptor(&[41, 38]);
        bytes[12] = 5;
        assert_eq!(temperatures_from_descriptor(&bytes), [41, 38]);
        assert_eq!(temperatures_from_descriptor(&bytes[..10]), [0i16; 0]);
    }

    fn device_descriptor(vendor: &str, product: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; 40];
        for (field, text) in [(12, vendor), (16, product)] {
            if text.is_empty() {
                continue;
            }
            let offset = bytes.len() as u32;
            bytes[field..field + 4].copy_from_slice(&offset.to_le_bytes());
            bytes.extend(text.bytes().chain([0]));
        }
        bytes
    }

    #[test]
    fn the_model_joins_vendor_and_product_without_padding() {
        let bytes = device_descriptor("ATA     ", "Samsung SSD 870 EVO 1TB ");
        assert_eq!(model_from_descriptor(&bytes), "ATA Samsung SSD 870 EVO 1TB");
        let nvme = device_descriptor("", "WDC WDS960G2G0C-00AJM0");
        assert_eq!(model_from_descriptor(&nvme), "WDC WDS960G2G0C-00AJM0");
        let mut broken = nvme.clone();
        broken[16] = 0xFF;
        assert_eq!(model_from_descriptor(&broken), "");
    }
}
