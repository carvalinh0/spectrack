//! What the overlay shows and how, in the spirit of Afterburner's settings:
//! one block per component, and per metric whether it is shown, its format,
//! color and size. A block keeps a component's metrics together, so another
//! component's line never falls between them.

use crate::reading::{Component, Kind, Metric};
use crate::theme::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    /// The text with the thin colored line of `infos.png` under its row.
    TextAndBar,
    /// The text with a graph of recent values under its row.
    TextAndGraph,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Normal,
    /// The regular font at twice its size, as the FPS of `infos.png`.
    Large,
}

/// How a block names its component on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Title {
    /// "CPU", "GPU", "RAM".
    Short,
    /// The detected name, such as "Ryzen 7 9800X3D".
    Name,
    Custom(String),
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub metric: Metric,
    pub shown: bool,
    pub format: Format,
    pub size: Size,
    /// Overrides the theme's value color.
    pub color: Option<Rgb>,
}

impl Item {
    pub const fn new(metric: Metric, format: Format) -> Self {
        Self {
            metric,
            shown: true,
            format,
            size: Size::Normal,
            color: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub component: Component,
    pub title: Title,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub blocks: Vec<Block>,
}

impl Default for Layout {
    /// The overlay of `infos.png`, with VRAM in the GPU's block.
    fn default() -> Self {
        let block = |kind, items| Block {
            component: Component::first(kind),
            title: Title::Short,
            items,
        };
        let fps = Item {
            size: Size::Large,
            ..Item::new(Metric::Fps, Format::Text)
        };
        let usage = || Item::new(Metric::Usage, Format::TextAndBar);
        let temperature = || Item::new(Metric::Temperature, Format::Text);
        let memory = || Item::new(Metric::Memory, Format::TextAndBar);
        Self {
            blocks: vec![
                block(
                    Kind::Frames,
                    vec![
                        fps,
                        Item::new(Metric::FrameGeneration, Format::Text),
                        Item::new(Metric::FrameTime, Format::TextAndGraph),
                        Item::new(Metric::Low1, Format::Text),
                        Item::new(Metric::Low01, Format::Text),
                    ],
                ),
                block(Kind::Cpu, vec![usage(), temperature()]),
                block(Kind::Gpu, vec![usage(), temperature(), memory()]),
                block(Kind::Memory, vec![memory()]),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shows_the_reference_metrics_once_each() {
        let layout = Layout::default();
        let shown: Vec<(Kind, Metric)> = layout
            .blocks
            .iter()
            .flat_map(|b| b.items.iter().map(|i| (b.component.kind, i.metric)))
            .collect();
        let kinds: Vec<Kind> = layout.blocks.iter().map(|b| b.component.kind).collect();
        assert_eq!(kinds, [Kind::Frames, Kind::Cpu, Kind::Gpu, Kind::Memory]);
        assert_eq!(shown.len(), 11);
        for (index, pair) in shown.iter().enumerate() {
            assert!(!shown[index + 1..].contains(pair), "{pair:?} twice");
        }
        assert!(layout.blocks.iter().flat_map(|b| &b.items).all(|i| i.shown));
    }
}
