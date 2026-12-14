//! Everything Windows: sensors, ETW frame timing, the settings file, hotkeys,
//! tray and the overlay windows. Kept in one crate so the rest of the
//! workspace stays portable.

mod adapters;
mod adlx;
mod amd_sensors;
mod bluetooth;
mod bridge;
mod clipboard;
mod config_file;
mod counters;
mod cpuid;
mod disks;
mod elevation;
mod font_files;
mod foreground;
mod gpu_counters;
mod gpu_reader;
mod igcl;
mod instance;
mod intel_sensors;
mod kernel_trace;
mod layered_window;
mod locale;
mod nvapi;
mod nvml;
mod overlay;
mod pawnio;
mod presentmon;
mod smbus;
mod smu;
mod super_io;
mod system_memory;
mod system_reader;
mod tcp_stats;
mod theme_files;
mod tray;

pub use clipboard::{clipboard_text, set_clipboard_text};
pub use config_file::{config_path, keep_unreadable_config, read_config, write_config};
pub use elevation::{alert, relaunch_elevated};
pub use font_files::monospaced_fonts;
pub use foreground::foreground_process_id;
pub use gpu_reader::{GpuDevice, GpuReader, GpuReport};
pub use instance::{SingleInstance, single_instance, stop_traces_on_panic};
pub use kernel_trace::KernelReader;
pub use locale::user_language;
pub use overlay::{App, Event, Frame, Hotkey, Image, Key, run};
pub use presentmon::{FramesStatus, PresentMon};
pub use system_reader::{SystemReader, SystemReport};
pub use theme_files::{download, read_limited, save_theme, theme_names, theme_path, themes_folder};
