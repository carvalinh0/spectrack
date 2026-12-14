//! Pure logic: metrics, 1% and 0.1% lows, config, themes, i18n and per-game
//! profiles. No I/O, threads, clock or platform types, so every result is
//! deterministic and testable with plain data.
#![forbid(unsafe_code)]

pub mod battery;
pub mod board;
pub mod bridge;
pub mod capture;
pub mod config;
pub mod cpu;
pub mod dimm;
pub mod disk;
pub mod display;
pub mod format;
pub mod frames;
pub mod games;
pub mod gpu;
pub mod history;
pub mod i18n;
pub mod kernel;
pub mod memory;
pub mod playback;
pub mod presentmon;
pub mod reading;
pub mod settings;
pub mod smu;
pub mod tcp;
pub mod theme;
pub mod windows;
