//! Windows' performance counters (PDH), read by English path so they
//! resolve on a Windows in any language. Rates such as usage come from two
//! collections, so the first one returns none of them.

use spectrack_core::gpu::CounterValue;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};

pub struct CounterQuery {
    query: PDH_HQUERY,
    counters: Vec<PDH_HCOUNTER>,
}

impl CounterQuery {
    /// Paths with a `(*)` instance, such as `\GPU Engine(*)\Utilization
    /// Percentage`. `None` when any of them does not exist here.
    pub fn open(paths: &[&str]) -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: a null source means the live system; `query` outlives
        // the call.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let counters: Option<Vec<PDH_HCOUNTER>> =
            paths.iter().map(|path| add(query, path)).collect();
        let Some(counters) = counters else {
            // SAFETY: opened above and not used after this.
            unsafe { PdhCloseQuery(query) };
            return None;
        };
        Some(Self { query, counters })
    }

    /// Every instance of each counter, in the order of `open`'s paths;
    /// `None` when the collection failed.
    pub fn collect(&mut self) -> Option<Vec<Vec<CounterValue>>> {
        // SAFETY: the query is open until `drop`.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        Some(
            self.counters
                .iter()
                .map(|&counter| values(counter))
                .collect(),
        )
    }
}

impl Drop for CounterQuery {
    fn drop(&mut self) {
        // SAFETY: closes the counters too; none is used after this.
        unsafe { PdhCloseQuery(self.query) };
    }
}

fn add(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut counter = null_mut();
    // SAFETY: `path` is null-terminated; both outlive the call.
    (unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0)
        .then_some(counter)
}

/// Every instance with a valid value, from the last collection.
fn values(counter: PDH_HCOUNTER) -> Vec<CounterValue> {
    let (mut bytes, mut count) = (0, 0);
    // SAFETY: with no buffer the call only reports the size it needs.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, null_mut())
    };
    if status != PDH_MORE_DATA {
        return Vec::new();
    }
    // `u64`s keep the items, which hold an `f64`, aligned.
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
    let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    // SAFETY: `buffer` has the size asked for. The values come from the
    // collection already made, so the size does not change in between.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items)
    };
    if status != 0 {
        return Vec::new();
    }
    // SAFETY: PDH wrote `count` items at the start of `buffer`, and their
    // names inside it, null-terminated.
    let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
    items
        .iter()
        .filter(|item| {
            matches!(
                item.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            )
        })
        .map(|item| CounterValue {
            // SAFETY: as above.
            instance: unsafe { wide(item.szName) },
            // SAFETY: `PDH_FMT_DOUBLE` fills the `f64` of the union.
            value: unsafe { item.FmtValue.Anonymous.doubleValue },
        })
        .collect()
}

/// # Safety
/// `text` must point to a null-terminated UTF-16 string.
unsafe fn wide(text: *const u16) -> String {
    // SAFETY: the caller vouches for the terminating null.
    unsafe {
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    }
}
