//! Everything Windows: sensors, ETW frame timing, game detection, hotkeys and
//! tray. Kept in one crate so the rest of the workspace stays portable.

mod layered_window;

pub use layered_window::show_layered_window;
