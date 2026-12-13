//! Everything Windows: sensors, ETW frame timing, game detection, hotkeys,
//! tray and the overlay windows. Kept in one crate so the rest of the
//! workspace stays portable.

mod adapters;
mod elevation;
mod foreground;
mod gpu_counters;
mod layered_window;
mod locale;
mod nvml;
mod overlay;
mod presentmon;

pub use adapters::adapter_luids;
pub use elevation::relaunch_elevated;
pub use foreground::foreground_process_id;
pub use gpu_counters::GpuCounterQuery;
pub use locale::user_language;
pub use nvml::Nvml;
pub use overlay::{App, Event, Frame, Image, Key, run};
pub use presentmon::{FramesStatus, PresentMon};
