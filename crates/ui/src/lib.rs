//! Screens and navigation built with ratatui on our own cell-grid backend.
//! Lays out what `spectrack-core` computes; never computes metrics itself.
#![forbid(unsafe_code)]

mod menu;
mod overlay;

pub use menu::{Action, Input, Menu};
pub use overlay::overlay;
use ratatui_core::buffer::Buffer;
use spectrack_render::Primitive;
use unicode_width::UnicodeWidthStr;

/// A finished screen: the cell grid plus the pixel drawing it reserves room for.
pub struct Screen {
    pub buffer: Buffer,
    pub primitives: Vec<Primitive>,
}

/// Columns `text` takes in the grid: a Chinese character takes two, as
/// ratatui's `Buffer::set_string` lays it out.
fn width(text: &str) -> u16 {
    text.width() as u16
}
