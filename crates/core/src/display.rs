//! What the overlay shows and how, in the spirit of Afterburner's settings:
//! one block per component, and per metric whether it is shown, its graph,
//! color and size. A block keeps a component's metrics together, so another
//! component's line never falls between them.

use crate::reading::{Component, Kind, Metric};
use crate::theme::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// What is drawn with a value's text, which is always shown.
pub enum Graph {
    None,
    /// The thin colored line of `infos.png` under its row.
    UsageLine,
    /// The row filled to the value behind its text, as a bar.
    UsageFill,
    /// Vertical bars under the row: recent values, or one per thread for
    /// per-thread usage.
    Bars,
    /// Recent values as a line under the row.
    Line,
    /// Each thread's number and usage as text, with a horizontal usage bar
    /// behind it.
    StackedBars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Normal,
    /// The regular font at twice its size, as the FPS of `infos.png`.
    Large,
}

/// How a block names its component on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Title {
    /// "CPU", "GPU", "RAM".
    Short,
    /// The detected name, such as "Ryzen 7 9800X3D".
    Name,
    /// The block's `custom_title`, such as "GPU1".
    Custom,
    Hidden,
}

/// The order the menu cycles through.
pub const TITLES: [Title; 4] = [Title::Short, Title::Name, Title::Custom, Title::Hidden];

/// Colors offered for a value: the accents of `infos.png` plus red and
/// white. `None` in `Item::color` is the theme's color.
pub const COLORS: [(&str, Rgb); 7] = [
    ("red", Rgb(0xFF, 0x6E, 0x6E)),
    ("orange", Rgb(0xFF, 0xB0, 0x70)),
    ("yellow", Rgb(0xF3, 0xE7, 0x9C)),
    ("green", Rgb(0x9F, 0xEA, 0xB3)),
    ("blue", Rgb(0x7D, 0xBC, 0xFF)),
    ("purple", Rgb(0xCE, 0xA2, 0xFF)),
    ("white", Rgb(0xE6, 0xE9, 0xEA)),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub metric: Metric,
    pub shown: bool,
    pub graph: Graph,
    pub size: Size,
    /// Overrides the theme's value color.
    pub color: Option<Rgb>,
    /// Overrides the label of the item's row; the item then gets a row of
    /// its own, since rows are shared only under the same label.
    pub label: Option<String>,
}

impl Item {
    pub const fn new(metric: Metric, graph: Graph) -> Self {
        Self {
            metric,
            shown: true,
            graph,
            size: Size::Normal,
            color: None,
            label: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub component: Component,
    pub title: Title,
    /// Kept while another title is chosen, so cycling back restores it.
    pub custom_title: String,
    pub items: Vec<Item>,
}

/// The graphs the overlay can draw for a metric. A usage line or fill needs
/// a known maximum and a graph needs history, so FPS and the lows have none.
pub fn graphs(metric: Metric) -> &'static [Graph] {
    match metric {
        Metric::Usage | Metric::Memory => &[
            Graph::None,
            Graph::UsageLine,
            Graph::UsageFill,
            Graph::Bars,
            Graph::Line,
        ],
        Metric::FrameTime | Metric::Temperature => &[Graph::None, Graph::Bars, Graph::Line],
        Metric::ThreadUsage => &[Graph::None, Graph::Bars, Graph::StackedBars],
        Metric::Fps
        | Metric::FrameGeneration
        | Metric::Low1
        | Metric::Low01
        | Metric::Executable
        | Metric::FileVersion
        | Metric::GraphicsApi => &[Graph::None],
    }
}

/// Only the FPS has a large form, as in `infos.png`.
pub fn sizes(metric: Metric) -> &'static [Size] {
    match metric {
        Metric::Fps => &[Size::Normal, Size::Large],
        _ => &[Size::Normal],
    }
}

/// FPS, frame generation and frame time share the header line, and the
/// per-thread grid spans the row, so none has a label column.
pub fn takes_label(metric: Metric) -> bool {
    !matches!(
        metric,
        Metric::Fps | Metric::FrameGeneration | Metric::FrameTime | Metric::ThreadUsage
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub blocks: Vec<Block>,
}

impl Layout {
    /// Gives each detected component without a block one with the default
    /// items of its kind, after the last block of that kind, so several of
    /// the same kind are shown apart (task.md, "Nomes").
    pub fn add_detected(&mut self, components: &[Component]) {
        for &component in components {
            if self.blocks.iter().any(|b| b.component == component) {
                continue;
            }
            let mut defaults = Layout::default().blocks.into_iter();
            let Some(template) = defaults.find(|b| b.component.kind == component.kind) else {
                continue;
            };
            let at = self
                .blocks
                .iter()
                .rposition(|b| b.component.kind == component.kind)
                .map_or(self.blocks.len(), |last| last + 1);
            self.blocks.insert(
                at,
                Block {
                    component,
                    ..template
                },
            );
        }
    }
}

impl Default for Layout {
    /// The overlay of `infos.png`, with VRAM in the GPU's block.
    fn default() -> Self {
        let block = |kind, items| Block {
            component: Component::first(kind),
            title: Title::Short,
            custom_title: String::new(),
            items,
        };
        let fps = Item {
            size: Size::Large,
            ..Item::new(Metric::Fps, Graph::None)
        };
        let usage = || Item::new(Metric::Usage, Graph::UsageLine);
        let temperature = || Item::new(Metric::Temperature, Graph::None);
        let memory = || Item::new(Metric::Memory, Graph::UsageLine);
        let threads = Item {
            shown: false,
            ..Item::new(Metric::ThreadUsage, Graph::Bars)
        };
        let text = |metric| Item {
            shown: false,
            ..Item::new(metric, Graph::None)
        };
        Self {
            blocks: vec![
                block(
                    Kind::Frames,
                    vec![
                        fps,
                        Item::new(Metric::FrameGeneration, Graph::None),
                        Item::new(Metric::FrameTime, Graph::Bars),
                        Item::new(Metric::Low1, Graph::None),
                        Item::new(Metric::Low01, Graph::None),
                    ],
                ),
                block(Kind::Cpu, vec![usage(), temperature(), threads]),
                block(Kind::Gpu, vec![usage(), temperature(), memory()]),
                block(Kind::Memory, vec![memory()]),
                block(
                    Kind::Program,
                    vec![
                        text(Metric::Executable),
                        text(Metric::FileVersion),
                        text(Metric::GraphicsApi),
                    ],
                ),
                block(Kind::Spectrack, vec![text(Metric::FileVersion)]),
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
        assert_eq!(
            kinds,
            [
                Kind::Frames,
                Kind::Cpu,
                Kind::Gpu,
                Kind::Memory,
                Kind::Program,
                Kind::Spectrack
            ]
        );
        assert_eq!(shown.len(), 16);
        for (index, pair) in shown.iter().enumerate() {
            assert!(!shown[index + 1..].contains(pair), "{pair:?} twice");
        }
        // Metrics newer than `infos.png` start hidden, so the default stays.
        let hidden: Vec<Metric> = layout
            .blocks
            .iter()
            .flat_map(|b| &b.items)
            .filter(|i| !i.shown)
            .map(|i| i.metric)
            .collect();
        assert_eq!(
            hidden,
            [
                Metric::ThreadUsage,
                Metric::Executable,
                Metric::FileVersion,
                Metric::GraphicsApi,
                Metric::FileVersion
            ]
        );
    }

    #[test]
    fn a_second_gpu_gets_its_own_default_block_after_the_first() {
        let mut layout = Layout::default();
        layout.blocks[2].items[0].shown = false;
        let second = Component {
            kind: Kind::Gpu,
            index: 1,
        };
        layout.add_detected(&[Component::first(Kind::Gpu), second, second]);
        let components: Vec<Component> = layout.blocks.iter().map(|b| b.component).collect();
        let first = Component::first;
        assert_eq!(
            components,
            [
                first(Kind::Frames),
                first(Kind::Cpu),
                first(Kind::Gpu),
                second,
                first(Kind::Memory),
                first(Kind::Program),
                first(Kind::Spectrack)
            ]
        );
        // The new block starts from the defaults, not from the edited first GPU.
        assert_eq!(layout.blocks[3].items, Layout::default().blocks[2].items);
    }

    #[test]
    fn a_detected_component_with_no_block_of_its_kind_goes_last() {
        let mut layout = Layout::default();
        layout.blocks.retain(|b| b.component.kind != Kind::Cpu);
        layout.add_detected(&[Component::first(Kind::Cpu)]);
        assert_eq!(layout.blocks.last().unwrap().component.kind, Kind::Cpu);
    }

    #[test]
    fn program_texts_have_no_graph() {
        for metric in [Metric::Executable, Metric::FileVersion, Metric::GraphicsApi] {
            assert_eq!(graphs(metric), [Graph::None]);
        }
    }

    #[test]
    fn default_graphs_and_sizes_are_among_the_offered_choices() {
        for item in Layout::default().blocks.iter().flat_map(|b| &b.items) {
            assert!(graphs(item.metric).contains(&item.graph), "{item:?}");
            assert!(sizes(item.metric).contains(&item.size), "{item:?}");
        }
        assert_eq!(graphs(Metric::Memory).len(), 5);
        assert_eq!(
            graphs(Metric::Temperature),
            [Graph::None, Graph::Bars, Graph::Line]
        );
        assert_eq!(graphs(Metric::Low1), [Graph::None]);
        assert_eq!(
            graphs(Metric::ThreadUsage),
            [Graph::None, Graph::Bars, Graph::StackedBars]
        );
        assert_eq!(sizes(Metric::Usage), [Size::Normal]);
        assert!(!takes_label(Metric::Fps) && takes_label(Metric::Low1));
    }
}
