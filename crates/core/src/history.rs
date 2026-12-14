//! Recent values of the metrics that offer a bar or line graph besides the
//! frame time: usage, memory and temperature. A value is kept at each update
//! interval, so a graph costs no reading of its own (2026-12-14): it moves as
//! often as the text, once a second by default.

use crate::reading::{Component, Metric, Reading, Value};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug)]
pub struct Histories {
    /// Values kept per metric: as many as the graph has room for.
    capacity: usize,
    values: HashMap<(Component, Metric), VecDeque<f32>>,
}

impl Histories {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            values: HashMap::new(),
        }
    }

    /// Keeps each graphed reading's value, then gives it its history. A
    /// sensor that failed this time adds nothing.
    pub fn record(&mut self, readings: &mut [Reading]) {
        for reading in readings.iter() {
            let Some(value) = graph_value(reading) else {
                continue;
            };
            let values = self
                .values
                .entry((reading.component, reading.metric))
                .or_default();
            values.push_back(value);
            if values.len() > self.capacity {
                values.pop_front();
            }
        }
        self.apply(readings);
    }

    /// Gives readings rebuilt between intervals, such as after a change in
    /// the menu, the history they had.
    pub fn apply(&self, readings: &mut [Reading]) {
        for reading in readings.iter_mut() {
            if let Some(values) = self.values.get(&(reading.component, reading.metric)) {
                reading.history = values.iter().copied().collect();
            }
        }
    }
}

/// Memory is graphed as the percent used, so it shares the scale of usage.
fn graph_value(reading: &Reading) -> Option<f32> {
    match (reading.metric, reading.value.as_ref()?) {
        (Metric::Usage | Metric::Temperature, Value::Number(value)) => Some(*value),
        (Metric::Memory, Value::Ratio { used, total, .. }) if *total > 0.0 => {
            Some(used / total * 100.0)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::{Kind, Support};

    fn reading(kind: Kind, metric: Metric, value: Option<Value>) -> Reading {
        Reading {
            component: Component::first(kind),
            metric,
            support: Support::Yes,
            value,
            history: Vec::new(),
        }
    }

    fn sample(cpu: f32, used: f32) -> Vec<Reading> {
        vec![
            reading(Kind::Cpu, Metric::Usage, Some(Value::Number(cpu))),
            reading(
                Kind::Memory,
                Metric::Memory,
                Some(Value::Ratio {
                    used,
                    total: 32.0,
                    part: None,
                }),
            ),
            reading(Kind::Cpu, Metric::Power, Some(Value::Number(90.0))),
            reading(Kind::Gpu, Metric::Temperature, None),
        ]
    }

    #[test]
    fn graphed_metrics_keep_their_newest_values_up_to_the_capacity() {
        let mut histories = Histories::new(2);
        for (cpu, used) in [(10.0, 8.0), (20.0, 16.0), (30.0, 24.0)] {
            histories.record(&mut sample(cpu, used));
        }
        let mut readings = sample(40.0, 0.0);
        histories.apply(&mut readings);
        assert_eq!(readings[0].history, [20.0, 30.0]);
        assert_eq!(readings[1].history, [50.0, 75.0]);
        assert!(readings[2].history.is_empty());
        assert!(readings[3].history.is_empty());
    }

    #[test]
    fn record_gives_the_history_with_the_new_value() {
        let mut histories = Histories::new(3);
        histories.record(&mut sample(10.0, 8.0));
        let mut readings = sample(20.0, 8.0);
        histories.record(&mut readings);
        assert_eq!(readings[0].history, [10.0, 20.0]);
    }
}
