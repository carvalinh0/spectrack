//! Sensors read by HWiNFO or AIDA64 while one of them runs with its shared
//! memory turned on, so Spectrack can show what it does not read itself
//! (a Nuvoton board, a laptop's embedded controller). Their sensors are
//! offered in every block's [ + ] under the names the source gives; the
//! user picks them (2026-12-14).
//!
//! HWiNFO's layout follows its SDK header `hwisenssm2.h`, packed to one
//! byte; AIDA64's is the XML-like text its "External Applications" page
//! describes.

use crate::display::Layout;
use crate::reading::{Component, Kind, Metric, Reading, Support, Value};

/// "HWiS" read as a little-endian DWORD; HWiNFO writes "DEAD" once its
/// shared memory is turned off.
const HWINFO_SIGNATURE: &[u8; 4] = b"HWiS";
const HEADER_SIZE: usize = 44;
const NAME_SIZE: usize = 128;
const UNIT_SIZE: usize = 16;
/// Offsets in a sensor element.
const SENSOR_ID: usize = 0;
const SENSOR_INSTANCE: usize = 4;
const SENSOR_NAME_USER: usize = 8 + NAME_SIZE;
/// Newer HWiNFO appends UTF-8 copies of the user's names; older ones end
/// the sensor element before them.
const SENSOR_NAME_UTF8: usize = SENSOR_NAME_USER + NAME_SIZE;
/// Offsets in a reading element.
const READING_SENSOR: usize = 4;
const READING_ID: usize = 8;
const READING_LABEL_USER: usize = 12 + NAME_SIZE;
const READING_UNIT: usize = READING_LABEL_USER + NAME_SIZE;
const READING_VALUE: usize = READING_UNIT + UNIT_SIZE;
const READING_LABEL_UTF8: usize = READING_VALUE + 4 * 8;
const READING_UNIT_UTF8: usize = READING_LABEL_UTF8 + NAME_SIZE;

/// One value as the source shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgeSensor {
    /// Stays the same from one run of the source to the next.
    pub key: String,
    /// The device it belongs to, such as "CPU [#0]: AMD Ryzen 7 9800X3D".
    pub group: String,
    pub label: String,
    pub value: f64,
    pub unit: String,
}

/// A sensor seen since Spectrack started; its index in `Layout::bridge` is
/// the index of its `Kind::Bridge` component.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BridgeEntry {
    pub key: String,
    pub group: String,
    pub label: String,
}

/// `None` unless the bytes hold HWiNFO's live sensors.
pub fn parse_hwinfo(bytes: &[u8]) -> Option<Vec<BridgeSensor>> {
    if bytes.len() < HEADER_SIZE || &bytes[..4] != HWINFO_SIGNATURE {
        return None;
    }
    let header = |offset| u32_at(bytes, offset).map(|v| v as usize);
    let sensors = Section {
        offset: header(20)?,
        size: header(24)?,
        count: header(28)?,
    };
    let readings = Section {
        offset: header(32)?,
        size: header(36)?,
        count: header(40)?,
    };
    let groups: Vec<(u32, u32, String)> = (0..sensors.count)
        .map(|index| {
            let element = sensors.element(bytes, index)?;
            let name = preferred(element, SENSOR_NAME_UTF8, SENSOR_NAME_USER, NAME_SIZE);
            Some((
                u32_at(element, SENSOR_ID)?,
                u32_at(element, SENSOR_INSTANCE)?,
                name,
            ))
        })
        .collect::<Option<_>>()?;
    (0..readings.count)
        .map(|index| {
            let element = readings.element(bytes, index)?;
            let (id, instance, group) = groups.get(u32_at(element, READING_SENSOR)? as usize)?;
            let reading = u32_at(element, READING_ID)?;
            let value = element.get(READING_VALUE..READING_VALUE + 8)?;
            Some(BridgeSensor {
                key: format!("hwinfo:{id:08x}:{instance}:{reading:08x}"),
                group: group.clone(),
                label: preferred(element, READING_LABEL_UTF8, READING_LABEL_USER, NAME_SIZE),
                value: f64::from_le_bytes(value.try_into().ok()?),
                unit: preferred(element, READING_UNIT_UTF8, READING_UNIT, UNIT_SIZE),
            })
        })
        .collect()
}

struct Section {
    offset: usize,
    size: usize,
    count: usize,
}

impl Section {
    fn element<'a>(&self, bytes: &'a [u8], index: usize) -> Option<&'a [u8]> {
        let start = self.offset.checked_add(index.checked_mul(self.size)?)?;
        bytes.get(start..start.checked_add(self.size)?)
    }
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// The UTF-8 copy where the element has one, else the ANSI text, read as
/// Latin-1 so a degree sign survives.
fn preferred(element: &[u8], utf8: usize, ansi: usize, size: usize) -> String {
    let field = |offset: usize| {
        let field = element.get(offset..offset + size)?;
        let end = field.iter().position(|&b| b == 0).unwrap_or(size);
        Some(&field[..end])
    };
    match field(utf8).filter(|text| !text.is_empty()) {
        Some(text) => String::from_utf8_lossy(text).into_owned(),
        None => field(ansi)
            .unwrap_or_default()
            .iter()
            .map(|&b| char::from(b))
            .collect(),
    }
}

/// AIDA64's elements, and the unit each kind of element is in. Its system
/// values ("sys") mix units and are shown without one.
const AIDA64_UNITS: [(&str, &str); 7] = [
    ("sys", ""),
    ("temp", "°C"),
    ("fan", "RPM"),
    ("duty", "%"),
    ("volt", "V"),
    ("curr", "A"),
    ("pwr", "W"),
];

/// Values that are not numbers, such as the date, are left out.
pub fn parse_aida64(text: &str) -> Vec<BridgeSensor> {
    let mut sensors = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some((tag, unit)) = AIDA64_UNITS
            .into_iter()
            .find(|(tag, _)| after.starts_with(&format!("{tag}>")))
        else {
            rest = after;
            continue;
        };
        let close = format!("</{tag}>");
        let Some(end) = after.find(&close) else {
            break;
        };
        let inner = &after[..end];
        let field = |name: &str| -> Option<&str> {
            let open = format!("<{name}>");
            let from = inner.find(&open)? + open.len();
            Some(&inner[from..from + inner[from..].find('<')?])
        };
        if let (Some(id), Some(label), Some(Ok(value))) = (
            field("id"),
            field("label"),
            field("value").map(|v| v.trim().parse::<f64>()),
        ) {
            sensors.push(BridgeSensor {
                key: format!("aida64:{id}"),
                group: "AIDA64".to_string(),
                label: label.to_string(),
                value,
                unit: unit.to_string(),
            });
        }
        rest = &after[end + close.len()..];
    }
    sensors
}

/// One reading per bridged sensor some block shows. A sensor the source
/// no longer reports, or a source that was closed, shows `—`.
pub fn readings(layout: &Layout, sensors: &[BridgeSensor]) -> Vec<Reading> {
    let mut used: Vec<Component> = layout
        .blocks
        .iter()
        .flat_map(|block| &block.items)
        .map(|item| item.component)
        .filter(|component| component.kind == Kind::Bridge)
        .collect();
    used.sort_by_key(|component| component.index);
    used.dedup();
    used.into_iter()
        .map(|component| {
            let entry = layout.bridge.get(usize::from(component.index));
            let sensor = entry.and_then(|entry| sensors.iter().find(|s| s.key == entry.key));
            Reading {
                component,
                metric: Metric::Bridge,
                support: Support::Yes,
                value: sensor.map(|s| Value::Text(with_unit(s.value, &s.unit))),
                history: Vec::new(),
            }
        })
        .collect()
}

/// Tenths below 100, so a voltage keeps its decimals and a clock does not
/// carry noise.
fn with_unit(value: f64, unit: &str) -> String {
    let number = match value.abs() < 100.0 {
        true => format!("{value:.1}"),
        false => format!("{value:.0}"),
    };
    match unit {
        "" => number,
        "%" => format!("{number}%"),
        unit => format!("{number} {unit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{Block, Graph, Item, Title};

    const SENSOR_SIZE: usize = SENSOR_NAME_UTF8 + NAME_SIZE;
    const READING_SIZE: usize = READING_UNIT_UTF8 + UNIT_SIZE;

    fn put(bytes: &mut [u8], offset: usize, data: &[u8]) {
        bytes[offset..offset + data.len()].copy_from_slice(data);
    }

    /// HWiNFO's memory with one sensor and the given readings, each as
    /// (label in ANSI, label in UTF-8, unit in ANSI, value); `sensor_size`
    /// and `reading_size` choose an older or newer layout.
    fn hwinfo(
        sensor_size: usize,
        reading_size: usize,
        readings: &[(&[u8], &str, &[u8], f64)],
    ) -> Vec<u8> {
        let reading_offset = HEADER_SIZE + sensor_size;
        let mut bytes = vec![0; reading_offset + readings.len() * reading_size];
        put(&mut bytes, 0, HWINFO_SIGNATURE);
        for (offset, value) in [
            (20, HEADER_SIZE),
            (24, sensor_size),
            (28, 1),
            (32, reading_offset),
            (36, reading_size),
            (40, readings.len()),
        ] {
            put(&mut bytes, offset, &(value as u32).to_le_bytes());
        }
        let sensor = HEADER_SIZE;
        put(
            &mut bytes,
            sensor + SENSOR_ID,
            &0xF000_0300u32.to_le_bytes(),
        );
        put(
            &mut bytes,
            sensor + SENSOR_NAME_USER,
            b"CPU [#0]: AMD Ryzen 7 9800X3D",
        );
        for (index, (ansi, utf8, unit, value)) in readings.iter().enumerate() {
            let at = reading_offset + index * reading_size;
            put(
                &mut bytes,
                at + READING_ID,
                &(0x0100_0000u32 + index as u32).to_le_bytes(),
            );
            put(&mut bytes, at + READING_LABEL_USER, ansi);
            put(&mut bytes, at + READING_UNIT, unit);
            put(&mut bytes, at + READING_VALUE, &value.to_le_bytes());
            if reading_size >= READING_SIZE {
                put(&mut bytes, at + READING_LABEL_UTF8, utf8.as_bytes());
            }
        }
        bytes
    }

    #[test]
    fn hwinfo_readings_carry_their_sensor_label_unit_and_a_stable_key() {
        let bytes = hwinfo(
            SENSOR_SIZE,
            READING_SIZE,
            &[
                (b"CPU (Tctl/Tdie)", "CPU (Tctl/Tdie)", b"\xB0C", 61.25),
                (b"Temp\xE9rature", "Température", b"\xB0C", 40.0),
            ],
        );
        let sensors = parse_hwinfo(&bytes).unwrap();
        assert_eq!(
            sensors[0],
            BridgeSensor {
                key: "hwinfo:f0000300:0:01000000".into(),
                group: "CPU [#0]: AMD Ryzen 7 9800X3D".into(),
                label: "CPU (Tctl/Tdie)".into(),
                value: 61.25,
                unit: "°C".into(),
            }
        );
        // The UTF-8 copy wins over the ANSI text.
        assert_eq!(sensors[1].label, "Température");
    }

    #[test]
    fn older_hwinfo_without_utf8_copies_reads_its_ansi_text() {
        let bytes = hwinfo(
            SENSOR_NAME_UTF8,
            READING_LABEL_UTF8,
            &[(b"Temp\xE9rature", "", b"\xB0C", 40.0)],
        );
        let sensors = parse_hwinfo(&bytes).unwrap();
        assert_eq!(
            (sensors[0].label.as_str(), sensors[0].unit.as_str()),
            ("Température", "°C")
        );
    }

    #[test]
    fn hwinfo_turned_off_or_cut_short_gives_nothing() {
        let mut bytes = hwinfo(SENSOR_SIZE, READING_SIZE, &[(b"CPU", "CPU", b"%", 1.0)]);
        assert!(parse_hwinfo(&bytes[..bytes.len() - 1]).is_none());
        put(&mut bytes, 0, b"DEAD");
        assert!(parse_hwinfo(&bytes).is_none());
    }

    #[test]
    fn aida64_numbers_get_the_unit_of_their_kind_and_text_values_are_left_out() {
        let text = "<sys><id>SDATE</id><label>Date</label><value>12/14/2026</value></sys>\
                    <sys><id>SCPUUTI</id><label>CPU Utilization</label><value>12</value></sys>\
                    <temp><id>TCPU</id><label>CPU</label><value>45.5</value></temp>\
                    <fan><id>FCPU</id><label>CPU</label><value>1180</value></fan>\0";
        let sensors = parse_aida64(text);
        let summary: Vec<(&str, &str, f64, &str)> = sensors
            .iter()
            .map(|s| (s.key.as_str(), s.label.as_str(), s.value, s.unit.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                ("aida64:SCPUUTI", "CPU Utilization", 12.0, ""),
                ("aida64:TCPU", "CPU", 45.5, "°C"),
                ("aida64:FCPU", "CPU", 1180.0, "RPM"),
            ]
        );
    }

    fn sensor(key: &str, value: f64, unit: &str) -> BridgeSensor {
        BridgeSensor {
            key: key.into(),
            group: "AIDA64".into(),
            label: key.into(),
            value,
            unit: unit.into(),
        }
    }

    #[test]
    fn only_sensors_a_block_shows_are_read_and_a_missing_one_shows_a_dash() {
        let mut layout = Layout::default();
        let sensors = [
            sensor("aida64:TCPU", 45.53, "°C"),
            sensor("aida64:FCPU", 1180.4, "RPM"),
            sensor("aida64:DCPU", 37.0, "%"),
            sensor("aida64:VCPU", 1.1, "V"),
            sensor("aida64:PCPU", 50.0, "W"),
        ];
        layout.add_bridged(&sensors);
        let bridged = |index| Component {
            kind: Kind::Bridge,
            index,
        };
        let item = |index| Item::new(bridged(index), Metric::Bridge, Graph::None);
        layout.blocks.push(Block {
            component: None,
            title: Title::Custom,
            custom_title: "HWiNFO".into(),
            items: vec![item(1), item(0), item(2), item(3)],
        });
        let texts = |sensors: &[BridgeSensor]| -> Vec<(u16, Option<Value>)> {
            readings(&layout, sensors)
                .into_iter()
                .map(|r| (r.component.index, r.value))
                .collect()
        };
        let text = |s: &str| Some(Value::Text(s.into()));
        assert_eq!(
            texts(&sensors),
            [
                (0, text("45.5 °C")),
                (1, text("1180 RPM")),
                (2, text("37.0%")),
                (3, text("1.1 V"))
            ]
        );
        assert_eq!(texts(&sensors[1..2])[0], (0, None));
    }
}
