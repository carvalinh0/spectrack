//! Text pasted into the menu with Ctrl+V, such as a theme's link.

use std::ptr::null_mut;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

/// Windows' UTF-16 text format (`CF_UNICODETEXT`).
const UNICODE_TEXT: u32 = 13;

/// The clipboard's text, up to its first null; `None` when it holds no
/// text or another program has it open.
pub fn clipboard_text() -> Option<String> {
    // SAFETY: plain call; a null owner ties the clipboard to this task.
    if unsafe { OpenClipboard(null_mut()) } == 0 {
        return None;
    }
    // SAFETY: the clipboard is open, so its data stays valid until
    // `CloseClipboard`; the lock gives `GlobalSize` bytes, of which only
    // whole UTF-16 units are read.
    unsafe {
        let data = GetClipboardData(UNICODE_TEXT);
        let units = GlobalLock(data).cast::<u16>();
        let text = (!units.is_null()).then(|| {
            let length = GlobalSize(data) / size_of::<u16>();
            let all = std::slice::from_raw_parts(units, length);
            let end = all.iter().position(|&unit| unit == 0).unwrap_or(length);
            String::from_utf16_lossy(&all[..end])
        });
        if !units.is_null() {
            GlobalUnlock(data);
        }
        CloseClipboard();
        text
    }
}
