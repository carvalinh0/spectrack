//! The charge of wireless mice and headsets as Windows' Bluetooth stack
//! reports it: devices with the standard Battery Service over Bluetooth
//! LE, and headsets that send it over the hands-free profile. Receivers
//! with a protocol of their own (Logitech, Razer and others) report
//! nothing here.

use crate::reading::{Component, Kind, Metric, Reading, Support, Value};

/// One paired device that reports a charge.
#[derive(Clone, Debug, PartialEq)]
pub struct BatterySample {
    pub name: String,
    /// In percent, `None` while the device is not connected.
    pub percent: Option<u8>,
}

/// One component per device, in the order found, with its name.
pub fn readings(samples: &[BatterySample]) -> (Vec<Reading>, Vec<(Component, String)>) {
    samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let component = Component {
                kind: Kind::Battery,
                index: index as u16,
            };
            let percent = sample.percent.filter(|percent| *percent <= 100);
            let reading = Reading {
                component,
                metric: Metric::Battery,
                support: Support::Yes,
                value: percent.map(|percent| Value::Number(f32::from(percent))),
                history: Vec::new(),
            };
            (reading, (component, sample.name.clone()))
        })
        .unzip()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_device_is_a_named_component_and_a_disconnected_one_shows_a_dash() {
        let sample = |name: &str, percent| BatterySample {
            name: name.into(),
            percent,
        };
        let (readings, names) = readings(&[
            sample("MX Master 3S", Some(80)),
            sample("WH-1000XM5", None),
            sample("Broken", Some(255)),
        ]);
        let values: Vec<_> = readings.iter().map(|r| r.value.clone()).collect();
        assert_eq!(values, [Some(Value::Number(80.0)), None, None]);
        let second = Component {
            kind: Kind::Battery,
            index: 1,
        };
        assert_eq!(names[1], (second, "WH-1000XM5".to_string()));
        assert!(readings.iter().all(|r| r.metric == Metric::Battery));
    }
}
