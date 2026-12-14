//! Text pasted into the menu with Ctrl+V, such as a theme's link, and
//! the lines the Info tab copies.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};

/// Windows' UTF-16 text format (`CF_UNICODETEXT`).
const UNICODE_TEXT: u32 = 13;

/// The menu's window. Opened with a null owner, `EmptyClipboard` leaves the
/// clipboard without one, and Windows' documentation says
/// `SetClipboardData` then fails.
static OWNER: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

pub(crate) fn set_owner(window: HWND) {
    OWNER.store(window, Ordering::Relaxed);
}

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

/// Puts `text` on the clipboard, for the Info tab's Copy; `false` when
/// another program has the clipboard open.
pub fn set_clipboard_text(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: plain call; the owner is our menu window, or null before it
    // exists.
    if unsafe { OpenClipboard(OWNER.load(Ordering::Relaxed)) } == 0 {
        return false;
    }
    // SAFETY: the clipboard is open until `CloseClipboard`. The block holds
    // exactly `units`, copied while locked. Once `SetClipboardData` takes
    // it, the system owns it; only when it refuses is it freed here.
    unsafe {
        EmptyClipboard();
        let bytes = size_of_val(units.as_slice());
        let data = GlobalAlloc(GMEM_MOVEABLE, bytes);
        let target = GlobalLock(data).cast::<u16>();
        let placed = !target.is_null() && {
            std::ptr::copy_nonoverlapping(units.as_ptr(), target, units.len());
            GlobalUnlock(data);
            !SetClipboardData(UNICODE_TEXT, data).is_null()
        };
        if !placed && !data.is_null() {
            GlobalFree(data);
        }
        CloseClipboard();
        placed
    }
}
