//! The icon in the notification area: Spectrack runs there with no window
//! of its own in the taskbar. Left click opens the settings; right click
//! offers Settings, Show or hide overlay and Exit.

use std::ptr::null_mut;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIcon, CreatePopupMenu, DestroyIcon,
    DestroyMenu, GetCursorPos, GetSystemMetrics, HICON, MF_STRING, MSGFLT_ALLOW, PostMessageW,
    RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};

/// Our one icon in the notification area.
const ICON_ID: u32 = 1;

/// What the right-click menu returns, in the order of its labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Settings,
    ToggleOverlay,
    Exit,
}

const CHOICES: [Choice; 3] = [Choice::Settings, Choice::ToggleOverlay, Choice::Exit];

/// The icon, removed from the notification area when dropped.
pub struct Tray {
    window: HWND,
    icon: HICON,
}

impl Tray {
    /// Shell messages about the icon come to `window` as `callback`, with
    /// the mouse message in the low word of `lParam`.
    pub fn add(window: HWND, callback: u32) -> Self {
        // Spectrack runs elevated, and Windows drops messages from Explorer,
        // which is not, to an elevated window unless it lets them in: without
        // this, clicks on the icon and `taskbar_created` never arrive.
        for message in [callback, taskbar_created()] {
            // SAFETY: plain call on a live window of this thread.
            unsafe { ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, null_mut()) };
        }
        // SAFETY: plain query.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
        let tray = Self {
            window,
            icon: create_icon(size),
        };
        tray.show(callback);
        tray
    }

    /// Adds the icon again, as after Explorer restarts and the taskbar
    /// comes back empty.
    pub fn show(&self, callback: u32) {
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = callback;
        data.hIcon = self.icon;
        let tip: Vec<u16> = "Spectrack".encode_utf16().collect();
        data.szTip[..tip.len()].copy_from_slice(&tip);
        // SAFETY: `data` is filled for `NIM_ADD` and outlives the call.
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    /// Shows the right-click menu at the pointer and waits for a choice;
    /// `None` when it is dismissed.
    pub fn choose(&self, owner: HWND, labels: &[String; 3]) -> Option<Choice> {
        // SAFETY: the menu is ours until `DestroyMenu`; every string is
        // null-terminated and outlives `AppendMenuW`, which copies it. The
        // owner must be in the foreground for the menu to close when the
        // user clicks elsewhere, and the posted `WM_NULL` lets it close at
        // once (both from the documentation of `TrackPopupMenu`).
        unsafe {
            let menu = CreatePopupMenu();
            for (id, label) in labels.iter().enumerate() {
                let text: Vec<u16> = label.encode_utf16().chain([0]).collect();
                AppendMenuW(menu, MF_STRING, id + 1, text.as_ptr());
            }
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            SetForegroundWindow(owner);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
            let id = TrackPopupMenu(menu, flags, point.x, point.y, 0, owner, null_mut());
            PostMessageW(owner, WM_NULL, 0, 0);
            DestroyMenu(menu);
            usize::try_from(id - 1)
                .ok()
                .and_then(|index| CHOICES.get(index).copied())
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is plain data, valid zeroed.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.window;
        data.uID = ICON_ID;
        data
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let data = self.data();
        // SAFETY: removes the icon `add` put there and frees ours; both fail
        // harmlessly if already gone.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyIcon(self.icon);
        }
    }
}

/// The message Explorer sends every top-level window when the taskbar is
/// created again, as after Explorer restarts: icons must then be added again.
pub fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| {
        let name: Vec<u16> = "TaskbarCreated".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is null-terminated and outlives the call.
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

fn create_icon(size: u32) -> HICON {
    let color: Vec<u8> = icon_pixels(size).into_iter().flatten().collect();
    // All clear: with 32-bit color the alpha channel decides what shows.
    let mask = vec![0u8; mask_bytes(size)];
    // SAFETY: both buffers have the sizes `CreateIcon` reads for a
    // `size` x `size` icon at 32 bits per pixel and 1 for the mask, and
    // outlive the call, which copies them.
    unsafe {
        CreateIcon(
            null_mut(),
            size as i32,
            size as i32,
            1,
            32,
            mask.as_ptr(),
            color.as_ptr(),
        )
    }
}

/// A monochrome bitmap's rows are padded to 16 bits.
fn mask_bytes(size: u32) -> usize {
    (size.div_ceil(16) * 2 * size) as usize
}

/// Three rising bars in the overlay's green, bottom-aligned, as BGRA rows
/// from the top, on a clear background.
fn icon_pixels(size: u32) -> Vec<[u8; 4]> {
    const GREEN: [u8; 4] = [0x50, 0xD0, 0x50, 0xFF];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    let bar = size / 4;
    let gap = (size - 3 * bar) / 4;
    (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .map(|(x, y)| {
            let left = x
                .checked_sub(gap)
                .map(|x| (x / (bar + gap), x % (bar + gap)));
            let lit = left.is_some_and(|(index, offset)| {
                let height = size * (index + 2) / 4;
                index < 3 && offset < bar && y >= size - height
            });
            if lit { GREEN } else { CLEAR }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_three_rising_bars_on_a_clear_background() {
        let size = 16;
        let pixels = icon_pixels(size);
        assert_eq!(pixels.len(), 256);
        let at = |x: u32, y: u32| pixels[(y * size + x) as usize][3] != 0;
        let columns: Vec<u32> = (0..size)
            .map(|x| (0..size).filter(|&y| at(x, y)).count() as u32)
            .collect();
        // Clear, then a bar, a gap and two taller bars.
        assert_eq!(
            columns,
            [0, 8, 8, 8, 8, 0, 12, 12, 12, 12, 0, 16, 16, 16, 16, 0]
        );
        assert!(!at(1, 0) && at(1, 15));
        assert_eq!(mask_bytes(16), 32);
        assert_eq!(mask_bytes(20), 80);
    }
}
