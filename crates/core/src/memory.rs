//! System memory readings from what Windows reports: RAM in use, the commit
//! charge, and each process's private bytes from the system's process
//! list, so the game's share is found by its id without opening it.

use crate::reading::{Component, Metric, Reading, Support, Value};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemorySample {
    pub total_bytes: u64,
    /// Free and standby memory, which Windows hands out on demand.
    pub available_bytes: u64,
    pub commit_bytes: u64,
    /// RAM plus the paging files as they are sized now.
    pub commit_limit_bytes: u64,
    pub processes: Vec<ProcessMemory>,
}

/// One process's private bytes: memory committed to it alone, in RAM or
/// in the paging file ("Commit size" in Task Manager's details). The list's
/// documented fields have no private working set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessMemory {
    pub pid: u32,
    pub private_bytes: u64,
}

/// `sample` is `None` when Windows did not answer; `game` is the program in
/// focus, whose share is empty but supported when there is none.
pub fn readings(
    component: Component,
    sample: Option<&MemorySample>,
    game: Option<u32>,
) -> Vec<Reading> {
    let reading = |metric, support, value| Reading {
        component,
        metric,
        support,
        value,
        history: Vec::new(),
    };
    let Some(s) = sample else {
        return [Metric::Memory, Metric::CommitCharge, Metric::GameMemory]
            .map(|metric| reading(metric, Support::Unsupported, None))
            .into();
    };
    let gb = |bytes: u64| (bytes as f64 / GIB) as f32;
    let game_gb = game.and_then(|pid| {
        s.processes
            .iter()
            .find(|p| p.pid == pid)
            .map(|p| gb(p.private_bytes))
    });
    // The game's share stays out of the RAM bar: `infos.png` draws RAM in
    // one color.
    let ratio = |used: u64, total: u64| Value::Ratio {
        used: gb(used),
        total: gb(total),
        part: None,
    };
    vec![
        reading(
            Metric::Memory,
            Support::Yes,
            Some(ratio(
                s.total_bytes.saturating_sub(s.available_bytes),
                s.total_bytes,
            )),
        ),
        reading(
            Metric::CommitCharge,
            Support::Yes,
            Some(ratio(s.commit_bytes, s.commit_limit_bytes)),
        ),
        reading(Metric::GameMemory, Support::Yes, game_gb.map(Value::Number)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const RAM: Component = Component::first(Kind::Memory);
    const GAME: u32 = 4242;
    const GIB_BYTES: u64 = 1 << 30;

    fn sample() -> MemorySample {
        MemorySample {
            total_bytes: 32 * GIB_BYTES,
            available_bytes: 18 * GIB_BYTES,
            commit_bytes: 20 * GIB_BYTES,
            commit_limit_bytes: 40 * GIB_BYTES,
            processes: vec![
                ProcessMemory {
                    pid: 1000,
                    private_bytes: GIB_BYTES,
                },
                ProcessMemory {
                    pid: GAME,
                    private_bytes: 6 * GIB_BYTES + GIB_BYTES / 2,
                },
            ],
        }
    }

    fn value_of(readings: &[Reading], metric: Metric) -> (Support, Option<Value>) {
        let reading = readings.iter().find(|r| r.metric == metric).unwrap();
        (reading.support, reading.value.clone())
    }

    #[test]
    fn ram_and_commit_are_in_gib_and_the_game_share_apart() {
        let r = readings(RAM, Some(&sample()), Some(GAME));
        let ratio = |used, total, part| (Support::Yes, Some(Value::Ratio { used, total, part }));
        assert_eq!(value_of(&r, Metric::Memory), ratio(14.0, 32.0, None));
        assert_eq!(value_of(&r, Metric::CommitCharge), ratio(20.0, 40.0, None));
        assert_eq!(
            value_of(&r, Metric::GameMemory),
            (Support::Yes, Some(Value::Number(6.5)))
        );
    }

    #[test]
    fn without_a_game_its_share_is_empty_but_supported() {
        let r = readings(RAM, Some(&sample()), None);
        assert_eq!(value_of(&r, Metric::GameMemory), (Support::Yes, None));
        // A game the list does not have, such as one that just closed.
        let r = readings(RAM, Some(&sample()), Some(7));
        assert_eq!(value_of(&r, Metric::GameMemory), (Support::Yes, None));
    }

    #[test]
    fn without_an_answer_from_windows_nothing_is_supported() {
        let r = readings(RAM, None, Some(GAME));
        assert!(r.iter().all(|r| r.support == Support::Unsupported));
    }
}
