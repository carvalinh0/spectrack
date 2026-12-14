//! The icon in the notification area: Spectrack runs there with no window
//! of its own in the taskbar. Left click opens the settings; right click
//! offers Settings, Show or hide overlay and Exit.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, DestroyIcon, DestroyMenu,
    GetCursorPos, GetSystemMetrics, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_STRING,
    MSGFLT_ALLOW, PostMessageW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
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
            icon: load_icon(size),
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

/// The logo `apps/spectrack/spectrack.rc` embeds in the executable under
/// this id, so the tray, the taskbar and Explorer show the same icon.
const APP_ICON: usize = 1;

/// The logo at `size` pixels, as Windows picks it from the sizes the icon
/// file holds. A null icon (no resource, as in a test build) shows an empty
/// slot rather than failing.
fn load_icon(size: u32) -> HICON {
    // SAFETY: plain calls; the id is a resource ordinal passed as a pointer,
    // as `MAKEINTRESOURCEW` does, and the icon is freed in `drop`.
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            APP_ICON as *const u16,
            IMAGE_ICON,
            size as i32,
            size as i32,
            LR_DEFAULTCOLOR,
        )
    }
}
