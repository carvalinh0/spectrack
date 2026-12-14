//! AMD's SMU metrics table (step 4e, approved on 2026-12-14): PPT, TDC, EDC
//! and the fabric and memory controller clocks of a Ryzen. The table is
//! undocumented and its layout changes with the BIOS, so only the versions
//! whose offsets LibreHardwareMonitor maps (`Hardware/RyzenSMU.cs`) are
//! read; any other version shows `—`. Not checked on the 9800X3D yet.

use crate::reading::{Component, Metric, Reading, Support, Value};

/// The table as the SMU wrote it: its version and its 32-bit floats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SmuTable {
    pub version: u32,
    pub values: Vec<f32>,
}

/// Floats to read: LibreHardwareMonitor's largest mapped table is
/// 0x994 bytes (Granite Ridge).
pub const TABLE_FLOATS: usize = 0x994 / 4;

/// The metrics, in order, and where each table version keeps them.
const METRICS: [Metric; 5] = [
    Metric::Ppt,
    Metric::Tdc,
    Metric::Edc,
    Metric::FabricClock,
    Metric::UncoreClock,
];

fn offsets(version: u32) -> Option<[usize; 5]> {
    match version {
        // Zen 5, Granite Ridge.
        0x0062_1202 => Some([1, 9, 51, 71, 75]),
        // Zen 4, Raphael.
        0x0054_0004 => Some([3, 48, 49, 70, 74]),
        _ => None,
    }
}

/// PPT in watts, TDC and EDC in amperes, the clocks in MHz.
pub fn readings(component: Component, table: Result<&SmuTable, Support>) -> Vec<Reading> {
    let values: [Option<f32>; 5] = match table {
        Ok(table) => match offsets(table.version) {
            Some(offsets) => offsets.map(|at| table.values.get(at).copied()),
            None => [None; 5],
        },
        Err(_) => [None; 5],
    };
    let support = match table {
        Ok(table) if offsets(table.version).is_some() => Support::Yes,
        Ok(_) => Support::Unsupported,
        Err(support) => support,
    };
    METRICS
        .into_iter()
        .zip(values)
        .map(|(metric, value)| Reading {
            component,
            metric,
            support,
            value: value.map(Value::Number),
            history: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const CPU: Component = Component::first(Kind::Cpu);

    fn values(readings: &[Reading]) -> Vec<Option<f32>> {
        readings
            .iter()
            .map(|r| match r.value {
                Some(Value::Number(n)) => Some(n),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn granite_ridge_offsets() {
        let mut table = SmuTable {
            version: 0x0062_1202,
            values: vec![0.0; TABLE_FLOATS],
        };
        for (at, value) in [
            (1, 88.5),
            (9, 61.0),
            (51, 120.0),
            (71, 2000.0),
            (75, 3000.0),
        ] {
            table.values[at] = value;
        }
        let r = readings(CPU, Ok(&table));
        assert_eq!(
            values(&r),
            [
                Some(88.5),
                Some(61.0),
                Some(120.0),
                Some(2000.0),
                Some(3000.0)
            ]
        );
        assert!(r.iter().all(|r| r.support == Support::Yes));
    }

    #[test]
    fn an_unmapped_version_or_a_missing_module_shows_nothing() {
        let table = SmuTable {
            version: 0x0062_1203,
            values: vec![1.0; TABLE_FLOATS],
        };
        let r = readings(CPU, Ok(&table));
        assert_eq!(values(&r), [None; 5]);
        assert!(r.iter().all(|r| r.support == Support::Unsupported));
        let r = readings(CPU, Err(Support::NeedsPawnIo));
        assert!(r.iter().all(|r| r.support == Support::NeedsPawnIo));
    }
}
