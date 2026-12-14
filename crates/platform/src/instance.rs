//! One copy of Spectrack at a time, and its trace sessions stopped however
//! it ends. Both sessions have fixed names: a second copy would stop the
//! first one's at its start, and the first to exit would stop them for both.

use crate::{kernel_trace, presentmon};
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::null;
use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
use windows_sys::Win32::System::Threading::CreateMutexW;

/// Global, as the trace sessions are: another user's copy counts too.
const MUTEX: &str = "Global\\Spectrack";

/// Held while this copy runs; Windows frees it when the process ends.
pub struct SingleInstance {
    _mutex: OwnedHandle,
}

/// `None` when another copy already runs.
pub fn single_instance() -> io::Result<Option<SingleInstance>> {
    let name: Vec<u16> = MUTEX.encode_utf16().chain([0]).collect();
    // SAFETY: `name` is null-terminated and outlives the call; null means
    // default security.
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // Read before any other call can change the last error.
    let existed = io::Error::last_os_error().raw_os_error() == Some(ERROR_ALREADY_EXISTS as i32);
    // SAFETY: a new handle this function owns.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    Ok((!existed).then_some(SingleInstance { _mutex: handle }))
}

/// Stops both trace sessions when the main thread panics. A panic in a
/// window's callback aborts without dropping the readers, and a session
/// left behind keeps its buffers until the next start. Other threads'
/// panics end only their reader, so the sessions stay.
pub fn stop_traces_on_panic() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        if std::thread::current().name() == Some("main") {
            presentmon::stop_session();
            kernel_trace::stop_session();
        }
    }));
}
