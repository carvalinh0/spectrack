//! Intel PresentMon (MIT) runs hidden as a child process and writes its CSV
//! to a pipe; this module only starts it and hands over the lines, which
//! `core` parses. PresentMon reads the frames from ETW, so nothing runs
//! inside the game (user ruling, 2026-12-13).

use std::io::{self, BufRead, BufReader, Read};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::ptr::null;
use std::sync::mpsc::{self, Receiver, TryIter};
use std::thread;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, ControlTraceW, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_PROPERTIES,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

/// Shipped next to `spectrack.exe`.
const EXECUTABLE: &str = "PresentMon.exe";

/// Our own trace session, so a PresentMon the user runs keeps its own.
const SESSION: &str = "Spectrack";

/// `--stop_existing_session` frees the session when a crashed Spectrack
/// left it behind.
const ARGUMENTS: [&str; 9] = [
    "--output_stdout",
    "--no_console_stats",
    "--stop_existing_session",
    "--session_name",
    SESSION,
    "--track_frame_type",
    "--track_pc_latency",
    "--exclude",
    "spectrack.exe",
];

/// Spectrack runs only elevated (see `relaunch_elevated`), so a stop is
/// never for want of rights.
pub enum FramesStatus {
    Running,
    Stopped,
}

pub struct PresentMon {
    child: Child,
    lines: Receiver<String>,
    /// Closing it ends PresentMon also when Spectrack is killed. Its trace
    /// session outlives it until `stop_session` or the next start.
    _job: OwnedHandle,
}

impl PresentMon {
    /// Fails with `NotFound` when `PresentMon.exe` is not next to the
    /// executable.
    pub fn start() -> io::Result<Self> {
        let path = std::env::current_exe()?.with_file_name(EXECUTABLE);
        let job = kill_on_close_job()?;
        // Suspended until it is in the job: a Spectrack killed in between
        // would otherwise leave it running.
        let mut child = Command::new(path)
            .args(ARGUMENTS)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()?;
        // SAFETY: both handles are live for the call.
        let assigned =
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } != 0;
        let started = match assigned {
            true => resume(child.id()),
            false => Err(io::Error::last_os_error()),
        };
        if let Err(error) = started {
            let _ = child.kill();
            return Err(error);
        }
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, lines) = mpsc::channel();
        // Ends when PresentMon closes its output, or when `lines` is dropped.
        thread::spawn(move || read_lines(BufReader::new(stdout), |line| sender.send(line).is_ok()));
        Ok(Self {
            child,
            lines,
            _job: job,
        })
    }

    /// The CSV lines written since the last call, header first.
    pub fn lines(&self) -> TryIter<'_, String> {
        self.lines.try_iter()
    }

    pub fn status(&mut self) -> FramesStatus {
        match self.child.try_wait() {
            Ok(None) => FramesStatus::Running,
            _ => FramesStatus::Stopped,
        }
    }
}

impl Drop for PresentMon {
    /// A killed PresentMon leaves its trace session running, with its
    /// buffers, so the session is stopped by name as well.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        stop_session();
    }
}

/// Stops PresentMon's trace session, if it runs. Windows writes the
/// session's name and log file back on a stop, so the buffer has room for
/// both at their longest, 1024 characters each.
pub(crate) fn stop_session() {
    const ROOM: usize = 1024;
    #[repr(C)]
    struct Stop {
        properties: EVENT_TRACE_PROPERTIES,
        names: [u16; 2 * ROOM],
    }
    let mut stop = Box::new(Stop {
        properties: EVENT_TRACE_PROPERTIES::default(),
        names: [0; 2 * ROOM],
    });
    let header = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    stop.properties.Wnode.BufferSize = size_of::<Stop>() as u32;
    stop.properties.LoggerNameOffset = header;
    stop.properties.LogFileNameOffset = header + (ROOM * 2) as u32;
    let name: Vec<u16> = SESSION.encode_utf16().chain([0]).collect();
    // SAFETY: `stop` is as large as its `BufferSize` says and `name` is
    // null-terminated; both outlive the call. A session that does not run
    // is an error we ignore.
    unsafe {
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            name.as_ptr(),
            &mut stop.properties,
            EVENT_TRACE_CONTROL_STOP,
        )
    };
}

/// Resumes the one thread of a process created suspended.
fn resume(process_id: u32) -> io::Result<()> {
    // SAFETY: plain call; the handle is owned below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle this function owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: a live snapshot and an entry whose size is set.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == process_id {
            return resume_thread(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) } != 0;
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "PresentMon has no thread",
    ))
}

fn resume_thread(thread_id: u32) -> io::Result<()> {
    // SAFETY: plain call; the handle is owned below.
    let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, thread_id) };
    if thread.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle this function owns.
    let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
    // SAFETY: a live thread handle with the right to resume.
    match unsafe { ResumeThread(thread.as_raw_handle()) } {
        u32::MAX => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Hands each line to `send` until it returns false or the output ends.
/// PresentMon writes its console output as UTF-16, as its error text on a
/// pipe shows, but its CSV files as UTF-8; the first two bytes say which
/// this is, so a version that changes it keeps working.
fn read_lines(mut reader: impl BufRead, mut send: impl FnMut(String) -> bool) {
    let mut start = [0; 2];
    if reader.read_exact(&mut start).is_err() {
        return;
    }
    let utf16 = start[1] == 0 || start == [0xFF, 0xFE];
    let mut reader = start.chain(reader);
    let next = if utf16 { utf16_line } else { utf8_line };
    while let Some(line) = next(&mut reader) {
        if !send(line) {
            return;
        }
    }
}

fn utf8_line(reader: &mut dyn BufRead) -> Option<String> {
    let mut bytes = Vec::new();
    match reader.read_until(b'\n', &mut bytes) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(without_newline(
            String::from_utf8_lossy(&bytes).into_owned(),
        )),
    }
}

/// Splits on whole UTF-16 units, so a character with a 0x0A byte in it
/// does not end the line.
fn utf16_line(reader: &mut dyn BufRead) -> Option<String> {
    let mut units = Vec::new();
    let mut pair = [0; 2];
    while reader.read_exact(&mut pair).is_ok() {
        match u16::from_le_bytes(pair) {
            0x0A => return Some(without_newline(String::from_utf16_lossy(&units))),
            unit => units.push(unit),
        }
    }
    (!units.is_empty()).then(|| without_newline(String::from_utf16_lossy(&units)))
}

fn without_newline(line: String) -> String {
    line.trim_end_matches(['\r', '\n']).to_string()
}

fn kill_on_close_job() -> io::Result<OwnedHandle> {
    // SAFETY: plain call; null means no name and default security.
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `handle` is a new handle this function owns.
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    // SAFETY: zero is valid for this plain C struct.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `limits` is the struct this class expects, with its size.
    let set = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(bytes: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        read_lines(bytes, |line| {
            lines.push(line);
            true
        });
        lines
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn reads_utf16_console_output_by_whole_units() {
        // U+010A is the bytes 0A 01: a byte split would end the line there.
        let bytes = utf16("\u{feff}Application,ProcessID\r\nGame\u{10a}.exe,42\r\nlast");
        assert_eq!(
            lines_of(&bytes),
            [
                "\u{feff}Application,ProcessID",
                "Game\u{10a}.exe,42",
                "last"
            ]
        );
    }

    #[test]
    fn reads_utf8_output() {
        let bytes = "\u{feff}Application,ProcessID\r\ngame.exe,42\n".as_bytes();
        assert_eq!(
            lines_of(bytes),
            ["\u{feff}Application,ProcessID", "game.exe,42"]
        );
    }

    #[test]
    fn stops_when_the_receiver_is_gone() {
        let mut sent = 0;
        read_lines("a\nb\nc\n".as_bytes(), |_| {
            sent += 1;
            false
        });
        assert_eq!(sent, 1);
    }
}
