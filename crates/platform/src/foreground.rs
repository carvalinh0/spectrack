//! The program the user is looking at, by the window in focus. Only its
//! process id is read: no handle to the game is opened.

use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// `None` while no window has the focus, as during a switch.
pub fn foreground_process_id() -> Option<u32> {
    let mut process_id = 0;
    // SAFETY: plain queries; a null or closed window leaves `process_id` 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process_id) };
    (process_id != 0).then_some(process_id)
}
