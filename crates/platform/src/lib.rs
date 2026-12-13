//! Everything Windows: sensors, ETW frame timing, game detection, hotkeys,
//! tray and the overlay windows. Kept in one crate so the rest of the
//! workspace stays portable.

mod layered_window;
mod locale;
mod overlay;

pub use locale::user_language;
pub use overlay::{App, Event, Frame, Image, Key, run};
