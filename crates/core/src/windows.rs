//! A fixed set of Windows' own performance counters that tell why a game
//! stutters when the frame rate alone does not: the scheduler's load,
//! time lost in drivers, paging and the standby list. Chosen by us rather
//! than typed by the user (2026-12-14).

use crate::gpu::CounterValue;
use crate::reading::{Component, Metric, Reading, Support, Value};

/// English paths, read in this order. The three standby lists add up to
/// what tools such as RAMMap call "Standby".
pub const PATHS: [&str; 8] = [
    r"\System\Context Switches/sec",
    r"\System\Processor Queue Length",
    r"\Processor(_Total)\% DPC Time",
    r"\Processor(_Total)\% Interrupt Time",
    r"\Memory\Pages/sec",
    r"\Memory\Standby Cache Core Bytes",
    r"\Memory\Standby Cache Normal Priority Bytes",
    r"\Memory\Standby Cache Reserve Bytes",
];

pub const METRICS: [Metric; 6] = [
    Metric::ContextSwitches,
    Metric::ProcessorQueue,
    Metric::DpcTime,
    Metric::InterruptTime,
    Metric::PagingRate,
    Metric::StandbyMemory,
];

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// `values` holds each path's instances, `None` when the counters cannot
/// be read. A rate has no value until its second collection: it shows `—`.
pub fn readings(component: Component, values: Option<&[Vec<CounterValue>]>) -> Vec<Reading> {
    let support = values.map_or(Support::Unsupported, |_| Support::Yes);
    let value =
        |path: usize| -> Option<f64> { values?.get(path)?.first().map(|counter| counter.value) };
    let standby = [5, 6, 7]
        .map(value)
        .into_iter()
        .sum::<Option<f64>>()
        .map(|bytes| bytes / GIB);
    let numbers = [value(0), value(1), value(2), value(3), value(4), standby];
    METRICS
        .into_iter()
        .zip(numbers)
        .map(|(metric, number)| Reading {
            component,
            metric,
            support,
            value: number.map(|n| Value::Number(n as f32)),
            history: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const WINDOWS: Component = Component::first(Kind::Windows);

    fn one(value: f64) -> Vec<CounterValue> {
        vec![CounterValue {
            instance: String::new(),
            value,
        }]
    }

    #[test]
    fn counters_become_numbers_and_the_standby_lists_add_up_in_gb() {
        let values = [
            one(52_000.0),
            one(3.0),
            one(1.5),
            one(0.25),
            one(12.0),
            one(GIB),
            one(2.0 * GIB),
            one(GIB / 2.0),
        ];
        let r = readings(WINDOWS, Some(&values));
        let numbers: Vec<_> = r.iter().map(|r| r.value.clone()).collect();
        let n = |v: f32| Some(Value::Number(v));
        assert_eq!(
            numbers,
            [n(52_000.0), n(3.0), n(1.5), n(0.25), n(12.0), n(3.5)]
        );
        assert!(r.iter().all(|r| r.support == Support::Yes));
    }

    #[test]
    fn a_rate_before_its_second_collection_and_a_missing_list_show_a_dash() {
        let mut values = vec![one(0.0); PATHS.len()];
        values[0] = Vec::new();
        values[6] = Vec::new();
        let r = readings(WINDOWS, Some(&values));
        assert_eq!(r[0].value, None);
        assert_eq!(r[1].value, Some(Value::Number(0.0)));
        assert_eq!(r[5].value, None);
    }

    #[test]
    fn without_the_counters_each_is_unsupported() {
        let r = readings(WINDOWS, None);
        assert_eq!(r.len(), METRICS.len());
        assert!(
            r.iter()
                .all(|r| r.support == Support::Unsupported && r.value.is_none())
        );
    }
}
