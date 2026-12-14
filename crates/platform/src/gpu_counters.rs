//! Windows' GPU performance counters, the ones Task Manager shows: engine
//! usage and memory per process and adapter. They are read from the
//! system's lists by process id, without opening the game.

use crate::counters::CounterQuery;
use spectrack_core::gpu::GpuCounters;

const ENGINES: &str = r"\GPU Engine(*)\Utilization Percentage";
const DEDICATED: &str = r"\GPU Process Memory(*)\Dedicated Usage";
const SHARED: &str = r"\GPU Process Memory(*)\Shared Usage";

pub struct GpuCounterQuery(CounterQuery);

impl GpuCounterQuery {
    /// `None` where the counters do not exist, as before Windows 10 1709.
    pub fn open() -> Option<Self> {
        CounterQuery::open(&[ENGINES, DEDICATED, SHARED]).map(Self)
    }

    /// Engine usage is a rate between two collections, so the first one
    /// returns no engines.
    pub fn collect(&mut self) -> GpuCounters {
        let Some([engines, dedicated, shared]) = self
            .0
            .collect()
            .and_then(|values| <[_; 3]>::try_from(values).ok())
        else {
            return GpuCounters::default();
        };
        GpuCounters {
            engines,
            dedicated,
            shared,
        }
    }
}
