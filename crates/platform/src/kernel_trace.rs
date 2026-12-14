//! Our own kernel trace session, apart from PresentMon's: disk I/O, hard
//! page faults, TCP/IP, DPCs, interrupts, and the thread and image events
//! that tie them to processes and drivers. It runs as a system logger
//! (Windows 8 and later allow several), so the one "NT Kernel Logger" stays
//! free for other tools. `core::kernel` decodes the events; this module
//! only runs the session and hands them over.

use spectrack_core::kernel::{Event, Input, Interval, KernelTrace, Rates};
use spectrack_core::reading::Support;
use std::ptr::null;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS};
use windows_sys::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_HEADER_FLAG_64_BIT_HEADER, EVENT_RECORD,
    EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG, EVENT_TRACE_FLAG_DISK_IO, EVENT_TRACE_FLAG_DPC,
    EVENT_TRACE_FLAG_IMAGE_LOAD, EVENT_TRACE_FLAG_INTERRUPT, EVENT_TRACE_FLAG_MEMORY_HARD_FAULTS,
    EVENT_TRACE_FLAG_NETWORK_TCPIP, EVENT_TRACE_FLAG_THREAD, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE, OpenTraceW,
    PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_RAW_TIMESTAMP,
    PROCESS_TRACE_MODE_REAL_TIME, PROCESSTRACE_HANDLE, ProcessTrace, StartTraceW,
    WNODE_FLAG_TRACED_GUID,
};
use windows_sys::Win32::System::Performance::QueryPerformanceFrequency;
use windows_sys::core::GUID;

const SESSION: &str = "Spectrack Kernel";
/// Identifies our session; any GUID of our own serves a system logger.
const SESSION_GUID: u128 = 0x5b1e3c7a_9d42_4f6e_8a51_3c2d7e9f0a14;
const FLAGS: EVENT_TRACE_FLAG = EVENT_TRACE_FLAG_DISK_IO
    | EVENT_TRACE_FLAG_MEMORY_HARD_FAULTS
    | EVENT_TRACE_FLAG_NETWORK_TCPIP
    | EVENT_TRACE_FLAG_DPC
    | EVENT_TRACE_FLAG_INTERRUPT
    | EVENT_TRACE_FLAG_THREAD
    | EVENT_TRACE_FLAG_IMAGE_LOAD;
/// Timestamps in performance-counter ticks, the clock DPC and disk events
/// use in their own fields.
const QPC_CLOCK: u32 = 1;
/// Seconds before a real-time buffer is handed over even when not full,
/// so a quiet system still updates within the overlay's interval.
const FLUSH_SECONDS: u32 = 1;
/// `INVALID_PROCESSTRACE_HANDLE` on 64-bit Windows.
const INVALID_TRACE: u64 = u64::MAX;

pub struct KernelReader {
    trace: Arc<Mutex<KernelTrace>>,
    /// `Err` when the session could not start.
    status: Result<(), Support>,
    ticks_per_second: u64,
    since: Instant,
    latest: (Interval, Rates),
}

impl KernelReader {
    pub fn start() -> Self {
        let trace = Arc::new(Mutex::new(KernelTrace::default()));
        let status = start_session().and_then(|()| consume(Arc::clone(&trace)));
        let mut frequency = 0;
        // SAFETY: writes one integer; never fails on Windows XP and later.
        unsafe { QueryPerformanceFrequency(&mut frequency) };
        Self {
            trace,
            status,
            ticks_per_second: u64::try_from(frequency).unwrap_or(0),
            since: Instant::now(),
            latest: (Interval::default(), Rates::default()),
        }
    }

    /// Ends the interval the readings are taken over.
    pub fn update(&mut self) {
        let interval = match self.trace.lock() {
            Ok(mut trace) => trace.take(),
            Err(_) => Interval::default(),
        };
        let now = Instant::now();
        let rates = Rates {
            seconds: (now - self.since).as_secs_f64(),
            ticks_per_second: self.ticks_per_second,
        };
        self.since = now;
        self.latest = (interval, rates);
    }

    pub fn input(&self) -> Input<'_> {
        self.status.map(|()| (&self.latest.0, self.latest.1))
    }
}

impl Drop for KernelReader {
    /// Stopping the session ends `ProcessTrace`, and so the thread.
    fn drop(&mut self) {
        stop_session();
    }
}

/// `EVENT_TRACE_PROPERTIES` with the session's name after it, as
/// `StartTraceW` and `ControlTraceW` want it.
#[repr(C)]
struct Properties {
    properties: EVENT_TRACE_PROPERTIES,
    name: [u16; SESSION.len() + 1],
}

fn properties() -> Box<Properties> {
    let mut boxed = Box::new(Properties {
        properties: EVENT_TRACE_PROPERTIES::default(),
        name: [0; SESSION.len() + 1],
    });
    let p = &mut boxed.properties;
    p.Wnode.BufferSize = size_of::<Properties>() as u32;
    p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.Wnode.ClientContext = QPC_CLOCK;
    p.Wnode.Guid = GUID::from_u128(SESSION_GUID);
    p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
    p.EnableFlags = FLAGS;
    p.FlushTimer = FLUSH_SECONDS;
    p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    boxed
}

fn session_name() -> Vec<u16> {
    SESSION.encode_utf16().chain([0]).collect()
}

/// A session left by a Spectrack that crashed is stopped first.
fn start_session() -> Result<(), Support> {
    stop_session();
    let mut properties = properties();
    let name = session_name();
    let mut handle = CONTROLTRACE_HANDLE { Value: 0 };
    // SAFETY: `properties` is sized as its `BufferSize` says and `name` is
    // null-terminated; both outlive the call.
    let status = unsafe { StartTraceW(&mut handle, name.as_ptr(), &mut properties.properties) };
    match status {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED => Err(Support::NeedsAdmin),
        _ => Err(Support::Unsupported),
    }
}

pub(crate) fn stop_session() {
    let mut properties = properties();
    let name = session_name();
    // SAFETY: as in `start_session`; a session that does not exist is an
    // error we ignore.
    unsafe {
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            name.as_ptr(),
            &mut properties.properties,
            EVENT_TRACE_CONTROL_STOP,
        )
    };
}

/// Opens the session for reading and reads it on a thread of its own until
/// the session stops.
fn consume(trace: Arc<Mutex<KernelTrace>>) -> Result<(), Support> {
    let mut name = session_name();
    let mut logfile = EVENT_TRACE_LOGFILEW {
        LoggerName: name.as_mut_ptr(),
        Context: Arc::as_ptr(&trace).cast_mut().cast(),
        ..Default::default()
    };
    logfile.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME
        | PROCESS_TRACE_MODE_EVENT_RECORD
        | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
    logfile.Anonymous2.EventRecordCallback = Some(on_event);
    // SAFETY: `logfile` and the name it points to outlive the call, which
    // copies what it needs.
    let handle = unsafe { OpenTraceW(&mut logfile) };
    if handle.Value == INVALID_TRACE {
        stop_session();
        return Err(Support::Unsupported);
    }
    let handle = handle.Value;
    thread::spawn(move || {
        // The thread holds `trace`, which the callback's context points to,
        // until `ProcessTrace` returns.
        let _alive = trace;
        let handles = [PROCESSTRACE_HANDLE { Value: handle }];
        // SAFETY: an open trace handle; the call blocks until the session
        // stops, then the handle is closed once.
        unsafe {
            ProcessTrace(handles.as_ptr(), 1, null(), null());
            CloseTrace(handles[0]);
        }
    });
    Ok(())
}

/// Called by `ProcessTrace` on its thread for every event.
unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // SAFETY: Windows passes a valid record for the duration of the call;
    // its context is the `Mutex` the reading thread keeps alive.
    let (record, trace) = unsafe {
        let record = &*record;
        (record, &*record.UserContext.cast::<Mutex<KernelTrace>>())
    };
    let header = &record.EventHeader;
    let payload: &[u8] = match record.UserData.is_null() {
        true => &[],
        // SAFETY: Windows gives the data's address and length.
        false => unsafe {
            std::slice::from_raw_parts(
                record.UserData.cast::<u8>(),
                usize::from(record.UserDataLength),
            )
        },
    };
    let wide = u32::from(header.Flags) & EVENT_HEADER_FLAG_64_BIT_HEADER != 0;
    let event = Event {
        provider: guid_value(&header.ProviderId),
        opcode: header.EventDescriptor.Opcode,
        timestamp: header.TimeStamp,
        pointer_bytes: if wide { 8 } else { 4 },
        payload,
    };
    if let Ok(mut trace) = trace.lock() {
        // A panic here would abort the program: the event is lost instead.
        let push = std::panic::AssertUnwindSafe(|| trace.push(&event));
        let _ = std::panic::catch_unwind(push);
    }
}

fn guid_value(guid: &GUID) -> u128 {
    (u128::from(guid.data1) << 96)
        | (u128::from(guid.data2) << 80)
        | (u128::from(guid.data3) << 64)
        | u128::from(u64::from_be_bytes(guid.data4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guid_reads_as_the_number_it_is_written_as() {
        let value = spectrack_core::kernel::DISK_IO;
        assert_eq!(guid_value(&GUID::from_u128(value)), value);
    }
}
