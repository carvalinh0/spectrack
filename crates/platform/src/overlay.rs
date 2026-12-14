//! The overlay and the settings menu as two layered windows driven by one
//! loop. While the menu is closed the overlay takes neither the mouse nor the
//! focus, so the game keeps both. The menu key opens the menu, which takes
//! the focus and gives it back when it closes (user ruling, 2026-12-13).
//! With the menu open the overlay can be dragged anywhere; where it is
//! dropped is kept as its distance from the nearest corner of the window in
//! focus, which it then follows, or of its monitor (`Anchor`).

use crate::layered_window::{self, Surface};
use crate::tray::{self, Choice, Tray};
use spectrack_core::settings::{Anchor, Placement};
use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    ScreenToClient,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE, GetClientRect,
    GetForegroundWindow, GetMessageW, GetWindowRect, HTCAPTION, HWND_TOPMOST, KillTimer, MSG,
    PostMessageW, PostQuitMessage, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    WHEEL_DELTA, WINDOW_EX_STYLE, WM_APP, WM_CHAR, WM_DESTROY, WM_DPICHANGED, WM_EXITSIZEMOVE,
    WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST,
    WM_RBUTTONUP, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT,
};

/// Windows' reference DPI, 100% scaling.
const BASE_DPI: u32 = 96;

const MENU_HOTKEY_ID: i32 = 1;
const HIDE_HOTKEY_ID: i32 = 2;

const TICK_TIMER_ID: usize = 1;
const GRAPH_TIMER_ID: usize = 2;
const FOLLOW_TIMER_ID: usize = 3;

/// How often the overlay looks for the window in focus, to follow it: about
/// once a frame at 60 Hz and near the 15.6 ms of Windows' default timer
/// resolution, so a dragged window does not leave it behind for long. Each
/// look is three plain queries, and the overlay moves only when the window
/// did.
const FOLLOW_MS: u32 = 16;

/// Posted by the overlay when a drag ends, for the loop that owns the menu.
const OVERLAY_DROPPED: u32 = WM_APP;
/// What the shell sends the overlay about the tray icon.
const TRAY_CALLBACK: u32 = WM_APP + 1;
/// Posted by the overlay with the mouse message of a click on the icon in
/// `wParam`, for the loop.
const TRAY_CLICK: u32 = WM_APP + 2;
/// Posted by the overlay when the taskbar comes back without the icon.
const TRAY_RESTORE: u32 = WM_APP + 3;
/// Posted by either window when it moved to a monitor of another DPI, so
/// both are drawn again at their monitors' scales.
const DPI_CHANGED: u32 = WM_APP + 4;

/// Topmost, out of the taskbar and the Alt+Tab list.
const BASE_STYLE: WINDOW_EX_STYLE = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
/// The overlay never activates, and lets clicks through while the menu is
/// closed.
const OVERLAY_STYLE: WINDOW_EX_STYLE = BASE_STYLE | WS_EX_NOACTIVATE;

/// Straight RGBA pixels, row by row, at 100% scaling.
#[derive(Clone)]
pub struct Image {
    pub pixels: Vec<[u8; 4]>,
    pub width: u32,
    pub height: u32,
}

/// What both windows show; no menu means it is closed, no overlay that it
/// is hidden.
pub struct Frame {
    pub overlay: Option<Image>,
    /// Each overlay pixel becomes `overlay_zoom` x `overlay_zoom` on top of
    /// the screen's own scale: the 200% overlay scale.
    pub overlay_zoom: u32,
    pub overlay_position: Placement,
    pub anchor: Anchor,
    /// As `overlay_zoom`, for the menu.
    pub menu_zoom: u32,
    pub menu: Option<Image>,
}

/// A global key, with Ctrl held or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub control: bool,
    /// Virtual-key code.
    pub key: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    ShiftUp,
    ShiftDown,
    Backspace,
    /// Ctrl+V.
    Paste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The menu key, pressed anywhere.
    MenuKey,
    /// The key that hides or shows the overlay, pressed anywhere.
    HideKey,
    /// A key pressed in the menu.
    Key(Key),
    /// A character typed in the menu, after the keyboard layout and any IME.
    Char(char),
    /// A click in the menu, in the pixels of its image.
    Click { x: u32, y: u32 },
    /// The pointer moved over the menu, in the same pixels as `Click`.
    Hover { x: u32, y: u32 },
    /// Whole wheel notches with the pointer at this point of the menu, in
    /// the same pixels as `Click`; positive scrolls down.
    Wheel { notches: i16, x: u32, y: u32 },
    /// The update interval passed: read the sensors and frames again.
    Tick,
    /// Time to move the graphs on, apart from the text's interval.
    GraphTick,
    /// The overlay was dragged and dropped here.
    OverlayMoved(Placement),
}

pub trait App {
    fn frame(&mut self) -> Frame;
    /// How often `Event::Tick` comes, asked again after every event so a
    /// changed setting applies at once.
    fn tick_ms(&self) -> u32;
    /// How often `Event::GraphTick` comes; `None` stops it, so nothing is
    /// drawn that often while no graph needs it.
    fn graph_tick_ms(&self) -> Option<u32>;
    /// Returns whether the windows must be drawn again. The pointer moves
    /// many times a second, so a move that changes nothing should say no.
    fn handle(&mut self, event: Event) -> bool;
    /// The menu key and the hide key, asked again after every event so a
    /// changed key applies at once.
    fn hotkeys(&self) -> (Hotkey, Hotkey);
    /// The tray menu's labels, in the user's language: settings, show or
    /// hide overlay, exit.
    fn tray_labels(&self) -> [String; 3];
}

/// Runs until the overlay window is closed. Both keys are global hotkeys;
/// one another program holds is left out, and the tray icon still opens the
/// menu.
pub fn run(app: &mut dyn App) -> io::Result<()> {
    // SAFETY: plain call; without it Windows stretches the bitmap font blurry.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let overlay = layered_window::create(
        "SpectrackOverlay",
        Some(overlay_proc),
        OVERLAY_STYLE | WS_EX_TRANSPARENT,
    )?;
    let menu = layered_window::create("SpectrackMenu", Some(menu_proc), BASE_STYLE)?;
    crate::clipboard::set_owner(menu);
    let mut windows = Windows {
        overlay,
        menu,
        overlay_surface: Surface::new(),
        menu_surface: Surface::new(),
        tray: Tray::add(overlay, TRAY_CALLBACK),
        menu_dpi_scale: 1,
        menu_open: false,
        game: null_mut(),
        wheel: 0,
        tick_ms: 0,
        graph_ms: None,
        menu_zoom: 1,
        menu_size: (0, 0),
        hotkeys: None,
        followed: null_mut(),
        following: false,
        anchor: Anchor::Monitor,
        placement: Placement::default(),
    };
    let result = windows.run(app);
    // SAFETY: plain calls for the hotkeys registered above; one that was not
    // registered fails harmlessly.
    unsafe {
        UnregisterHotKey(null_mut(), MENU_HOTKEY_ID);
        UnregisterHotKey(null_mut(), HIDE_HOTKEY_ID);
    }
    result
}

/// Whether `hotkey` is now this thread's; it is not while another program
/// holds it.
fn register(id: i32, hotkey: Hotkey) -> bool {
    let control = if hotkey.control { MOD_CONTROL } else { 0 };
    // SAFETY: plain call; the hotkey belongs to this thread's queue.
    unsafe {
        RegisterHotKey(
            null_mut(),
            id,
            MOD_NOREPEAT | control,
            u32::from(hotkey.key),
        ) != 0
    }
}

struct Windows {
    overlay: HWND,
    menu: HWND,
    overlay_surface: Surface,
    menu_surface: Surface,
    tray: Tray,
    /// The menu's whole-pixel scale for its monitor's DPI, from its last
    /// drawing, so clicks map to the image as it was drawn.
    menu_dpi_scale: u32,
    menu_open: bool,
    /// The window that had the focus before the menu took it.
    game: HWND,
    /// Wheel delta short of a whole notch, see `wheel_notches`.
    wheel: i32,
    /// The menu's own zoom on top of `menu_dpi_scale`, from the last frame.
    menu_zoom: u32,
    /// The size of the menu's last image.
    menu_size: (u32, u32),
    /// The interval the tick timer runs at; 0 before it is armed.
    tick_ms: u32,
    /// The interval the graph timer runs at; `None` while it is stopped.
    graph_ms: Option<u32>,
    /// The keys registered last; `None` before the first.
    hotkeys: Option<(Hotkey, Hotkey)>,
    /// The last window in focus, not ours, that the overlay fits in.
    followed: HWND,
    /// Whether the follow timer runs.
    following: bool,
    /// Where the overlay goes, from the last frame.
    anchor: Anchor,
    placement: Placement,
}

impl Windows {
    fn run(&mut self, app: &mut dyn App) -> io::Result<()> {
        self.show(app.frame())?;
        self.arm_tick(app.tick_ms());
        self.arm_graph(app.graph_tick_ms());
        self.register(app.hotkeys());
        // SAFETY: `message` outlives every call that writes to it.
        let mut message: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: as above; the windows belong to this thread.
        while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
            let event = match message.message {
                OVERLAY_DROPPED => {
                    self.focus_menu();
                    self.dropped().map(Event::OverlayMoved)
                }
                TRAY_CLICK => self.tray_click(message.wParam as u32, app),
                TRAY_RESTORE => {
                    self.tray.show(TRAY_CALLBACK);
                    continue;
                }
                DPI_CHANGED => {
                    self.show(app.frame())?;
                    continue;
                }
                WM_TIMER if message.wParam == FOLLOW_TIMER_ID => {
                    self.follow();
                    continue;
                }
                _ => self.event(&message),
            };
            match event {
                Some(event) => {
                    if app.handle(event) {
                        self.show(app.frame())?;
                    }
                    self.arm_tick(app.tick_ms());
                    self.arm_graph(app.graph_tick_ms());
                    self.register(app.hotkeys());
                }
                // SAFETY: `message` came from `GetMessageW`.
                None => unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                },
            }
        }
        Ok(())
    }

    /// Left click on the tray icon works as the menu key; right click offers
    /// its menu, whose Exit closes the overlay and so ends the loop.
    fn tray_click(&self, mouse: u32, app: &dyn App) -> Option<Event> {
        match mouse {
            WM_LBUTTONUP => Some(Event::MenuKey),
            WM_RBUTTONUP => match self.tray.choose(self.menu, &app.tray_labels())? {
                Choice::Settings => (!self.menu_open).then_some(Event::MenuKey),
                Choice::ToggleOverlay => Some(Event::HideKey),
                Choice::Exit => {
                    // SAFETY: the overlay is a live window of this thread.
                    unsafe { DestroyWindow(self.overlay) };
                    None
                }
            },
            _ => None,
        }
    }

    /// Hotkeys, keys, clicks and pointer moves for the app; everything else goes to the
    /// window procedures.
    fn event(&mut self, message: &MSG) -> Option<Event> {
        match message.message {
            WM_HOTKEY if message.wParam == HIDE_HOTKEY_ID as WPARAM => Some(Event::HideKey),
            WM_HOTKEY => Some(Event::MenuKey),
            WM_TIMER if message.hwnd == self.overlay && message.wParam == GRAPH_TIMER_ID => {
                Some(Event::GraphTick)
            }
            WM_TIMER if message.hwnd == self.overlay => Some(Event::Tick),
            _ if message.hwnd == self.menu => self.menu_event(message),
            _ => None,
        }
    }

    /// Keys, characters and the pointer on the menu, in its image's pixels.
    fn menu_event(&mut self, message: &MSG) -> Option<Event> {
        let scale = self.menu_scale();
        let (x, y) = client_point(message.lParam);
        let (x, y) = (x / scale, y / scale);
        match message.message {
            WM_KEYDOWN => key(message.wParam, shift_down()).map(Event::Key),
            WM_CHAR => char_event(message.wParam),
            WM_LBUTTONDOWN => Some(Event::Click { x, y }),
            WM_MOUSEMOVE => Some(Event::Hover { x, y }),
            WM_MOUSEWHEEL => self.wheel(message),
            _ => None,
        }
    }

    /// Screen pixels per pixel of the menu's image.
    fn menu_scale(&self) -> u32 {
        self.menu_dpi_scale * self.menu_zoom
    }

    /// Registers the keys again when they changed. A key another program
    /// holds stays unregistered until it is changed again.
    fn register(&mut self, hotkeys: (Hotkey, Hotkey)) {
        if self.hotkeys == Some(hotkeys) {
            return;
        }
        self.hotkeys = Some(hotkeys);
        // SAFETY: plain calls for this thread's hotkeys; one not registered
        // fails harmlessly.
        unsafe {
            UnregisterHotKey(null_mut(), MENU_HOTKEY_ID);
            UnregisterHotKey(null_mut(), HIDE_HOTKEY_ID);
        }
        register(MENU_HOTKEY_ID, hotkeys.0);
        register(HIDE_HOTKEY_ID, hotkeys.1);
    }

    /// Setting the same timer id again replaces its interval.
    fn arm_tick(&mut self, tick_ms: u32) {
        if tick_ms != self.tick_ms {
            self.tick_ms = tick_ms;
            // SAFETY: live window of this thread; no callback, so the timer
            // arrives as `WM_TIMER` in this loop.
            unsafe { SetTimer(self.overlay, TICK_TIMER_ID, tick_ms, None) };
        }
    }

    fn arm_graph(&mut self, graph_ms: Option<u32>) {
        if graph_ms == self.graph_ms {
            return;
        }
        self.graph_ms = graph_ms;
        // SAFETY: live window of this thread; as for the tick timer. Killing
        // a timer that is not running fails harmlessly.
        unsafe {
            match graph_ms {
                Some(ms) => {
                    SetTimer(self.overlay, GRAPH_TIMER_ID, ms, None);
                }
                None => {
                    KillTimer(self.overlay, GRAPH_TIMER_ID);
                }
            }
        }
    }

    /// The wheel message carries the pointer in screen pixels, unlike the
    /// click and move messages.
    fn wheel(&mut self, message: &MSG) -> Option<Event> {
        let delta = (message.wParam >> 16) as u16 as i16;
        let notches = wheel_notches(&mut self.wheel, delta);
        let (x, y) = signed_point(message.lParam);
        let mut point = POINT { x, y };
        // SAFETY: `point` is a local the call writes back to.
        unsafe { ScreenToClient(self.menu, &mut point) };
        (notches != 0).then(|| Event::Wheel {
            notches,
            x: point.x.max(0) as u32 / self.menu_scale(),
            y: point.y.max(0) as u32 / self.menu_scale(),
        })
    }

    fn show(&mut self, frame: Frame) -> io::Result<()> {
        (self.anchor, self.placement) = (frame.anchor, frame.overlay_position);
        self.arm_follow(frame.overlay.is_some() && frame.anchor == Anchor::Window);
        match &frame.overlay {
            Some(image) => {
                let scale = dpi_scale(self.overlay) * frame.overlay_zoom.max(1);
                draw(self.overlay, &mut self.overlay_surface, image, scale)?;
                self.follow();
                // SAFETY: live window of this thread.
                unsafe { ShowWindow(self.overlay, SW_SHOWNOACTIVATE) };
            }
            // SAFETY: live window of this thread; hidden, it still gets the
            // timers.
            None => unsafe {
                ShowWindow(self.overlay, SW_HIDE);
            },
        }
        match frame.menu {
            Some(image) => {
                let zoom = frame.menu_zoom.max(1);
                let rescaled =
                    zoom != self.menu_zoom || self.menu_size != (image.width, image.height);
                (self.menu_zoom, self.menu_size) = (zoom, (image.width, image.height));
                self.menu_dpi_scale = dpi_scale(self.menu);
                let scale = self.menu_scale();
                draw(self.menu, &mut self.menu_surface, &image, scale)?;
                if !self.menu_open {
                    self.open_menu();
                } else if rescaled {
                    // A larger menu scale would push it off the monitor.
                    center_on_monitor_of(self.menu, self.overlay);
                }
            }
            None if self.menu_open => self.close_menu(),
            None => {}
        }
        Ok(())
    }

    fn arm_follow(&mut self, on: bool) {
        if on == self.following {
            return;
        }
        self.following = on;
        // SAFETY: live window of this thread; as for the tick timer.
        unsafe {
            if on {
                SetTimer(self.overlay, FOLLOW_TIMER_ID, FOLLOW_MS, None);
            } else {
                KillTimer(self.overlay, FOLLOW_TIMER_ID);
            }
        }
    }

    /// Takes the window in focus as the one to follow when it is not ours
    /// and the overlay fits in it, then puts the overlay at its placement,
    /// moving it only if that changed.
    fn follow(&mut self) {
        // SAFETY: plain query.
        let focused = unsafe { GetForegroundWindow() };
        let ours = focused == self.overlay || focused == self.menu;
        let fits = client_on_screen(focused)
            .zip(window_rect(self.overlay))
            .is_some_and(|(area, overlay)| can_follow(area, overlay));
        if !ours && fits {
            self.followed = focused;
        }
        let (Some(rect), Some(area)) = (window_rect(self.overlay), self.area()) else {
            return;
        };
        let size = (rect.right - rect.left, rect.bottom - rect.top);
        let (x, y) = position(self.placement, size, area);
        if (x, y) != (rect.left, rect.top) {
            move_to(self.overlay, x, y);
        }
    }

    /// What the placement is measured from: the followed window's client
    /// area, or the overlay's monitor while there is none or it is
    /// minimized or closed.
    fn area(&self) -> Option<RECT> {
        let followed = match self.anchor {
            Anchor::Window => client_on_screen(self.followed),
            Anchor::Monitor => None,
        };
        let overlay = window_rect(self.overlay)?;
        followed
            .filter(|area| can_follow(*area, overlay))
            .or_else(|| monitor_rect(self.overlay))
    }

    /// Where the user dropped the overlay, if Windows can tell.
    fn dropped(&self) -> Option<Placement> {
        Some(placement(window_rect(self.overlay)?, self.area()?))
    }

    fn open_menu(&mut self) {
        self.menu_open = true;
        // SAFETY: live windows of this thread. The hotkey that opened the
        // menu lets this process take the foreground.
        unsafe {
            self.game = GetForegroundWindow();
            center_on_monitor_of(self.menu, self.overlay);
            ShowWindow(self.menu, SW_SHOW);
            SetForegroundWindow(self.menu);
            set_style(self.overlay, OVERLAY_STYLE);
        }
    }

    /// The move loop of a drag takes the focus from the menu, which would
    /// leave Esc and the arrows with nowhere to go.
    fn focus_menu(&self) {
        if self.menu_open {
            // SAFETY: live window of this thread; the drag was the last input,
            // so this process may take the foreground.
            unsafe { SetForegroundWindow(self.menu) };
        }
    }

    fn close_menu(&mut self) {
        self.menu_open = false;
        // SAFETY: live windows of this thread; `game` may have closed, and
        // then `SetForegroundWindow` fails harmlessly.
        unsafe {
            set_style(self.overlay, OVERLAY_STYLE | WS_EX_TRANSPARENT);
            ShowWindow(self.menu, SW_HIDE);
            SetForegroundWindow(self.game);
        }
    }
}

fn shift_down() -> bool {
    // SAFETY: plain query of this thread's keyboard state; the high bit is set
    // while the key is down.
    unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 }
}

/// Keys `key` takes never reach `TranslateMessage`, so the characters left
/// are the typed ones; tab and the like are dropped. Ctrl+V arrives as the
/// control character SYN.
fn char_event(code: WPARAM) -> Option<Event> {
    const SYN: WPARAM = 0x16;
    if code == SYN {
        return Some(Event::Key(Key::Paste));
    }
    char::from_u32(code as u32)
        .filter(|ch| !ch.is_control())
        .map(Event::Char)
}

fn key(code: WPARAM, shift: bool) -> Option<Key> {
    let code = u16::try_from(code).ok()?;
    let key = match code {
        VK_BACK => Key::Backspace,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_RETURN => Key::Enter,
        VK_ESCAPE => Key::Escape,
        _ => return vertical(code, shift),
    };
    Some(key)
}

/// Up and Down; with Shift they move the selected row.
fn vertical(code: u16, shift: bool) -> Option<Key> {
    match (code, shift) {
        (VK_UP, true) => Some(Key::ShiftUp),
        (VK_DOWN, true) => Some(Key::ShiftDown),
        (VK_UP, false) => Some(Key::Up),
        (VK_DOWN, false) => Some(Key::Down),
        _ => None,
    }
}

/// The signed client coordinates packed in a mouse message, clamped to the
/// window.
fn client_point(lparam: LPARAM) -> (u32, u32) {
    let (x, y) = signed_point(lparam);
    (x.max(0) as u32, y.max(0) as u32)
}

/// Screen points left of or above the main monitor are negative.
fn signed_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam & 0xFFFF) as u16 as i16;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16;
    (x.into(), y.into())
}

/// A fine-grained wheel sends parts of a notch; they are kept in `pending`
/// until they add up to one. Windows counts away from the user as positive,
/// which scrolls up, so the sign is turned.
fn wheel_notches(pending: &mut i32, delta: i16) -> i16 {
    let notch = WHEEL_DELTA as i32;
    *pending += i32::from(delta);
    let notches = *pending / notch;
    *pending -= notches * notch;
    -(notches as i16)
}

/// Integer upscaling keeps the bitmap font sharp: 2x from 200%, 3x from
/// 300%; between them the overlay stays at the smaller whole size.
fn pixel_scale(dpi: u32) -> u32 {
    (dpi / BASE_DPI).max(1)
}

/// The scale for the monitor `window` is on: with per-monitor DPI, each
/// monitor has its own.
fn dpi_scale(window: HWND) -> u32 {
    // SAFETY: plain query on a live window of this thread.
    pixel_scale(unsafe { GetDpiForWindow(window) })
}

fn draw(window: HWND, surface: &mut Surface, image: &Image, scale: u32) -> io::Result<()> {
    let size = (image.width, image.height);
    layered_window::update(window, surface, &image.pixels, size, scale)
}

/// Where `window` was dropped, from the corner of `monitor` nearest to its
/// centre; a window dragged partly off the monitor counts as at its edge.
fn placement(window: RECT, monitor: RECT) -> Placement {
    let right = window.left + window.right > monitor.left + monitor.right;
    let bottom = window.top + window.bottom > monitor.top + monitor.bottom;
    let x = if right {
        monitor.right - window.right
    } else {
        window.left - monitor.left
    };
    let y = if bottom {
        monitor.bottom - window.bottom
    } else {
        window.top - monitor.top
    };
    Placement {
        right,
        bottom,
        x: x.max(0),
        y: y.max(0),
    }
}

/// The top-left of a window of `size` at `placement`, kept whole on
/// `monitor` when it grew or the monitor shrank.
fn position(placement: Placement, size: (i32, i32), monitor: RECT) -> (i32, i32) {
    let (width, height) = size;
    let x = if placement.right {
        monitor.right - placement.x - width
    } else {
        monitor.left + placement.x
    };
    let y = if placement.bottom {
        monitor.bottom - placement.y - height
    } else {
        monitor.top + placement.y
    };
    (
        x.clamp(monitor.left, (monitor.right - width).max(monitor.left)),
        y.clamp(monitor.top, (monitor.bottom - height).max(monitor.top)),
    )
}

/// A window too small to hold the overlay, such as the taskbar or a pop-up
/// that takes the focus for a moment, is not followed: the overlay would be
/// squeezed into it.
fn can_follow(area: RECT, overlay: RECT) -> bool {
    area.right - area.left >= overlay.right - overlay.left
        && area.bottom - area.top >= overlay.bottom - overlay.top
}

/// The client area of `window` in screen pixels: a game's frame, without
/// the title bar and the invisible resize borders of the window rectangle.
fn client_on_screen(window: HWND) -> Option<RECT> {
    let mut area = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: `area` and `origin` are locals written by the calls; a null
    // or closed window makes them fail.
    let found = unsafe {
        GetClientRect(window, &mut area) != 0 && ClientToScreen(window, &mut origin) != 0
    };
    found.then(|| RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + area.right,
        bottom: origin.y + area.bottom,
    })
}

fn center_on_monitor_of(window: HWND, anchor: HWND) {
    let (Some(rect), Some(monitor)) = (window_rect(window), monitor_rect(anchor)) else {
        return;
    };
    let x = (monitor.left + monitor.right - (rect.right - rect.left)) / 2;
    let y = (monitor.top + monitor.bottom - (rect.bottom - rect.top)) / 2;
    move_to(window, x, y);
}

fn window_rect(window: HWND) -> Option<RECT> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` is writable for the call.
    (unsafe { GetWindowRect(window, &mut rect) } != 0).then_some(rect)
}

/// The whole monitor, taskbar included: games in fullscreen cover it.
fn monitor_rect(window: HWND) -> Option<RECT> {
    // SAFETY: MONITORINFO is plain data; `cbSize` is set before the call.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcMonitor)
    }
}

fn move_to(window: HWND, x: i32, y: i32) {
    // SAFETY: live window of this thread.
    unsafe {
        SetWindowPos(
            window,
            HWND_TOPMOST,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

/// # Safety
/// `window` must be a live window of this thread.
unsafe fn set_style(window: HWND, style: WINDOW_EX_STYLE) {
    // SAFETY: guaranteed by the caller. Layered must stay set, or the
    // window loses its content.
    unsafe { SetWindowLongPtrW(window, GWL_EXSTYLE, (style | WS_EX_LAYERED) as isize) };
}

unsafe extern "system" fn overlay_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: called by Windows on this thread with a live window handle.
    unsafe {
        match message {
            // Reporting the caption everywhere lets the user drag it while
            // it takes the mouse, that is, while the menu is open.
            WM_NCHITTEST => HTCAPTION as LRESULT,
            WM_EXITSIZEMOVE => {
                PostMessageW(window, OVERLAY_DROPPED, 0, 0);
                0
            }
            // The shell sends these rather than posting them, so they never
            // reach the loop on their own.
            TRAY_CALLBACK => {
                PostMessageW(window, TRAY_CLICK, lparam as usize & 0xFFFF, 0);
                0
            }
            _ if message == tray::taskbar_created() => {
                PostMessageW(window, TRAY_RESTORE, 0, 0);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            WM_DPICHANGED => {
                PostMessageW(window, DPI_CHANGED, 0, 0);
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

unsafe extern "system" fn menu_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: called by Windows on this thread with a live window handle.
    unsafe {
        match message {
            // The image sets the size, so the size Windows suggests is not
            // taken.
            WM_DPICHANGED => {
                PostMessageW(window, DPI_CHANGED, 0, 0);
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn a_drop_keeps_the_distance_from_the_nearest_corner() {
        let monitor = rect(0, 0, 2560, 1440);
        let near_top_left = rect(300, 200, 630, 464);
        assert_eq!(
            placement(near_top_left, monitor),
            at(false, false, 300, 200)
        );
        let near_bottom_right = rect(2000, 1000, 2330, 1264);
        assert_eq!(
            placement(near_bottom_right, monitor),
            at(true, true, 230, 176)
        );
        let second_monitor = rect(2560, 0, 4480, 1080);
        let near_its_top_right = rect(4000, 100, 4330, 364);
        let dropped = placement(near_its_top_right, second_monitor);
        assert_eq!(dropped, at(true, false, 150, 100));
        // A wider overlay grows leftwards from the same right edge.
        assert_eq!(position(dropped, (500, 264), second_monitor), (3830, 100));
    }

    #[test]
    fn a_position_stays_on_its_monitor() {
        let monitor = rect(0, 0, 1920, 1080);
        assert_eq!(
            position(at(false, false, 1800, 8), (330, 264), monitor),
            (1590, 8)
        );
        assert_eq!(
            position(at(true, true, -50, -50), (330, 264), monitor),
            (1590, 816)
        );
        let dragged_past_the_edge = rect(-100, -40, 230, 224);
        assert_eq!(
            placement(dragged_past_the_edge, monitor),
            at(false, false, 0, 0)
        );
    }

    #[test]
    fn only_a_window_the_overlay_fits_in_is_followed() {
        let overlay = rect(0, 0, 330, 264);
        assert!(can_follow(rect(100, 100, 1380, 820), overlay));
        let taskbar = rect(0, 1392, 2560, 1440);
        assert!(!can_follow(taskbar, overlay));
        let minimized = rect(-32000, -32000, -32000, -32000);
        assert!(!can_follow(minimized, overlay));
    }

    fn at(right: bool, bottom: bool, x: i32, y: i32) -> Placement {
        Placement {
            right,
            bottom,
            x,
            y,
        }
    }

    #[test]
    fn scale_is_whole_and_at_least_one() {
        assert_eq!(pixel_scale(96), 1);
        assert_eq!(pixel_scale(144), 1);
        assert_eq!(pixel_scale(192), 2);
        assert_eq!(pixel_scale(288), 3);
        assert_eq!(pixel_scale(72), 1);
    }

    #[test]
    fn arrows_move_the_row_with_shift_and_other_keys_ignore_it() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F1;
        let keys = |shift| {
            [
                VK_UP, VK_DOWN, VK_LEFT, VK_RETURN, VK_ESCAPE, VK_BACK, VK_F1,
            ]
            .map(|code| key(WPARAM::from(code), shift))
        };
        assert_eq!(
            keys(false),
            [
                Some(Key::Up),
                Some(Key::Down),
                Some(Key::Left),
                Some(Key::Enter),
                Some(Key::Escape),
                Some(Key::Backspace),
                None
            ]
        );
        let shifted = keys(true);
        assert_eq!(
            shifted[..3],
            [Some(Key::ShiftUp), Some(Key::ShiftDown), Some(Key::Left)]
        );
    }

    #[test]
    fn clicks_are_signed_and_clamped() {
        assert_eq!(client_point(0x0020_0010), (16, 32));
        assert_eq!(client_point(0xFFFF_0005), (5, 0));
    }

    #[test]
    fn wheel_parts_add_up_to_notches_that_scroll_down_when_pulled() {
        let mut pending = 0;
        assert_eq!(wheel_notches(&mut pending, 120), -1);
        assert_eq!(wheel_notches(&mut pending, -240), 2);
        assert_eq!(wheel_notches(&mut pending, 40), 0);
        assert_eq!(wheel_notches(&mut pending, 40), 0);
        assert_eq!(wheel_notches(&mut pending, 40), -1);
        assert_eq!(pending, 0);
    }
}
