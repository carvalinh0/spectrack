//! Screens and navigation built with ratatui on our own cell-grid backend.
//! Lays out what `spectrack-core` computes; never computes metrics itself.
#![forbid(unsafe_code)]

mod overlay;

pub use overlay::overlay;
use ratatui_core::buffer::Buffer;
use spectrack_render::Primitive;

/// A finished screen: the cell grid plus the pixel drawing it reserves room for.
pub struct Screen {
    pub buffer: Buffer,
    pub primitives: Vec<Primitive>,
}
