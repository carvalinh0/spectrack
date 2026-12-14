//! What the overlay shows and how, in the spirit of Afterburner's settings:
//! one block per component, and per metric whether it is shown, its graph,
//! color and size. A block keeps a component's metrics together, so another
//! component's line never falls between them. The user may add categories
//! that gather copies of metrics from several components, and delete any
//! block (2026-12-13).

use crate::bridge::{BridgeEntry, BridgeSensor};
use crate::reading::{Component, Kind, Metric};
use crate::theme::Rgb;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Size {
    Normal,
    /// The regular font at twice its size, as the FPS of `infos.png`.
    Large,
}

/// How a block names its component on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// CPU metrics newer than `infos.png`, hidden at first, in the menu's order.
pub(crate) const CPU_EXTRAS: [Metric; 8] = [
    Metric::CoreClock,
    Metric::Power,
    Metric::CcdTemperature,
    Metric::Ppt,
    Metric::Tdc,
    Metric::Edc,
    Metric::FabricClock,
    Metric::UncoreClock,
];

/// The same for system memory.
pub(crate) const MEMORY_EXTRAS: [Metric; 4] = [
    Metric::CommitCharge,
    Metric::GameMemory,
    Metric::GameHardFaults,
    Metric::DimmTemperatures,
];

/// Disk, network and kernel metrics, all newer than `infos.png`.
pub(crate) const DISK_ITEMS: [Metric; 4] = [
    Metric::Temperature,
    Metric::GameDiskRead,
    Metric::GameDiskWrite,
    Metric::DiskResponse,
];
pub(crate) const NETWORK_ITEMS: [Metric; 5] = [
    Metric::GameSent,
    Metric::GameReceived,
    Metric::Ping,
    Metric::Jitter,
    Metric::PacketLoss,
];
pub(crate) const BOARD_ITEMS: [Metric; 2] = [Metric::BoardTemperatures, Metric::FanRpm];
/// Windows' counters, in `windows::METRICS` order.
pub(crate) const WINDOWS_ITEMS: [Metric; 6] = crate::windows::METRICS;
pub(crate) const KERNEL_ITEMS: [Metric; 4] = [
    Metric::DpcLatency,
    Metric::DpcDriver,
    Metric::IsrLatency,
    Metric::IsrDriver,
];

/// GPU metrics newer than `infos.png`, hidden at first, in the menu's order.
pub(crate) const GPU_EXTRAS: [Metric; 29] = [
    Metric::CoreClock,
    Metric::MemoryClock,
    Metric::Hotspot,
    Metric::MemoryJunction,
    Metric::CoreVoltage,
    Metric::Power,
    Metric::PowerLimit,
    Metric::Limiters,
    Metric::FanSpeed,
    Metric::FanRpm,
    Metric::MemoryControllerUsage,
    Metric::EncoderUsage,
    Metric::DecoderUsage,
    Metric::BusUsage,
    Metric::BusThroughput,
    Metric::PcieLink,
    Metric::PcieReplays,
    Metric::EccErrors,
    Metric::Engine3d,
    Metric::EngineCompute,
    Metric::EngineCopy,
    Metric::EngineDecode,
    Metric::EngineEncode,
    Metric::GameEngine3d,
    Metric::GameEngineCompute,
    Metric::GameEngineCopy,
    Metric::GameEngineDecode,
    Metric::GameEngineEncode,
    Metric::GameSharedMemory,
];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Item {
    /// Where the value is read; in a block of one component, that component.
    pub component: Component,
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
    pub const fn new(component: Component, metric: Metric, graph: Graph) -> Self {
        Self {
            component,
            metric,
            shown: true,
            graph,
            size: Size::Normal,
            color: None,
            label: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Block {
    /// `None` for a category the user made, whose items may come from
    /// several components.
    pub component: Option<Component>,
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
        Metric::CommitCharge => &[Graph::None, Graph::UsageLine, Graph::UsageFill],
        metric if PERCENT.contains(&metric) => &[Graph::None, Graph::UsageLine, Graph::UsageFill],
        _ => &[Graph::None],
    }
}

/// Percentages without history, so only a line or fill can show them.
const PERCENT: [Metric; 18] = [
    Metric::MemoryControllerUsage,
    Metric::EncoderUsage,
    Metric::DecoderUsage,
    Metric::BusUsage,
    Metric::PowerLimit,
    Metric::Engine3d,
    Metric::EngineCompute,
    Metric::EngineCopy,
    Metric::EngineDecode,
    Metric::EngineEncode,
    Metric::GameEngine3d,
    Metric::GameEngineCompute,
    Metric::GameEngineCopy,
    Metric::GameEngineDecode,
    Metric::GameEngineEncode,
    Metric::PacketLoss,
    Metric::DpcTime,
    Metric::InterruptTime,
];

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

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Layout {
    pub blocks: Vec<Block>,
    /// Every component found, kept when its block is deleted, so its metrics
    /// can still be added to a category (2026-12-13).
    pub detected: Vec<Component>,
    /// Every sensor HWiNFO or AIDA64 reported since Spectrack started, in
    /// the order first seen.
    pub bridge: Vec<BridgeEntry>,
}

impl Layout {
    /// Gives each component not detected before a block with the default
    /// items of its kind, after the last block of that kind, so several of
    /// the same kind are shown apart (task.md, "Nomes"). One seen before
    /// gets none: its block was deleted on purpose, and this runs at every
    /// reading and after a change of profile.
    pub fn add_detected(&mut self, components: &[Component]) {
        for &component in components {
            if self.detected.contains(&component) {
                continue;
            }
            self.detected.push(component);
            if self.blocks.iter().any(|b| b.component == Some(component)) {
                continue;
            }
            let of_kind = |b: &Block| b.component.is_some_and(|c| c.kind == component.kind);
            let mut defaults = Layout::default().blocks.into_iter();
            let Some(mut block) = defaults.find(of_kind) else {
                continue;
            };
            block.component = Some(component);
            for item in &mut block.items {
                item.component = component;
            }
            let at = self
                .blocks
                .iter()
                .rposition(of_kind)
                .map_or(self.blocks.len(), |last| last + 1);
            self.blocks.insert(at, block);
        }
    }

    /// The "Compact" profile: FPS, 1% low and the use and temperature of the
    /// CPU and GPU, in text, on as few rows as the overlay can take.
    pub fn compact() -> Self {
        const KEPT: [Metric; 5] = [
            Metric::Fps,
            Metric::FrameGeneration,
            Metric::Low1,
            Metric::Usage,
            Metric::Temperature,
        ];
        let mut layout = Self::default();
        for block in &mut layout.blocks {
            let processor = block
                .component
                .is_some_and(|c| matches!(c.kind, Kind::Frames | Kind::Cpu | Kind::Gpu));
            for item in &mut block.items {
                item.shown &= processor && KEPT.contains(&item.metric);
                item.graph = Graph::None;
                item.size = Size::Normal;
            }
        }
        layout
    }

    /// The "Complete" profile: every metric on, `—` and all; those this
    /// machine cannot read are left out by the overlay.
    pub fn complete() -> Self {
        let mut layout = Self::default();
        let items = layout.blocks.iter_mut().flat_map(|b| &mut b.items);
        items.for_each(|item| item.shown = true);
        layout
    }

    /// Keeps each sensor of HWiNFO or AIDA64 not seen before, so the index
    /// of one already chosen never changes; for the same reason nothing is
    /// pruned, and the list only grows with sensors never seen before. It
    /// runs at every reading with some 500 sensors, hence the set of keys.
    pub fn add_bridged(&mut self, sensors: &[BridgeSensor]) {
        let mut known: HashSet<&str> = self.bridge.iter().map(|entry| entry.key.as_str()).collect();
        let new: Vec<BridgeEntry> = sensors
            .iter()
            .filter(|sensor| known.insert(&sensor.key))
            .map(|sensor| BridgeEntry {
                key: sensor.key.clone(),
                group: sensor.group.clone(),
                label: sensor.label.clone(),
            })
            .collect();
        self.bridge.extend(new);
    }

    /// Whether a frame-time graph is on screen: only then is it worth drawing
    /// at every frame rather than at the text's interval.
    pub fn draws_frame_time_graph(&self) -> bool {
        self.blocks
            .iter()
            .flat_map(|block| &block.items)
            .any(|item| item.metric == Metric::FrameTime && item.shown && item.graph != Graph::None)
    }

    /// Copies, shown, of the default items of each detected component in the
    /// order of the default blocks, then the bridged sensors labeled as their
    /// source names them, less those the block already has.
    pub fn addable(&self, block: usize) -> Vec<Item> {
        let defaults = default_blocks();
        let rank = |component: &Component| {
            let of_kind = |b: &Block| b.component.is_some_and(|d| d.kind == component.kind);
            (defaults.iter().position(of_kind), component.index)
        };
        let mut detected = self.detected.clone();
        detected.sort_by_key(rank);
        let has = &self.blocks[block].items;
        let template = |component: Component| {
            let of_kind = |b: &&Block| b.component.is_some_and(|d| d.kind == component.kind);
            defaults.iter().find(of_kind).map_or(&[][..], |b| &b.items)
        };
        let bridged = self.bridge.iter().enumerate().map(|(index, entry)| {
            let component = Component {
                kind: Kind::Bridge,
                index: index as u16,
            };
            Item {
                label: Some(entry.label.clone()),
                ..Item::new(component, Metric::Bridge, Graph::None)
            }
        });
        detected
            .into_iter()
            .flat_map(|component| {
                template(component).iter().map(move |item| Item {
                    component,
                    shown: true,
                    ..item.clone()
                })
            })
            .chain(bridged)
            .filter(|item| {
                !has.iter()
                    .any(|i| i.component == item.component && i.metric == item.metric)
            })
            .collect()
    }
}

impl Default for Layout {
    /// The overlay of `infos.png`, with VRAM in the GPU's block.
    fn default() -> Self {
        let block = |kind, items: &dyn Fn(Component) -> Vec<Item>| {
            let component = Component::first(kind);
            Block {
                component: Some(component),
                title: Title::Short,
                custom_title: String::new(),
                items: items(component),
            }
        };
        let fps = |c| Item {
            size: Size::Large,
            ..Item::new(c, Metric::Fps, Graph::None)
        };
        let usage = |c| Item::new(c, Metric::Usage, Graph::UsageLine);
        let temperature = |c| Item::new(c, Metric::Temperature, Graph::None);
        let memory = |c| Item::new(c, Metric::Memory, Graph::UsageLine);
        let threads = |c| Item {
            shown: false,
            ..Item::new(c, Metric::ThreadUsage, Graph::Bars)
        };
        let text = |c, metric| Item {
            shown: false,
            ..Item::new(c, metric, Graph::None)
        };
        let blocks = vec![
            block(Kind::Frames, &|c| {
                vec![
                    fps(c),
                    Item::new(c, Metric::FrameGeneration, Graph::None),
                    Item::new(c, Metric::FrameTime, Graph::Bars),
                    Item::new(c, Metric::Low1, Graph::None),
                    Item::new(c, Metric::Low01, Graph::None),
                    text(c, Metric::DisplayLatency),
                    text(c, Metric::ClickLatency),
                    text(c, Metric::PcLatency),
                    text(c, Metric::GpuBusy),
                    text(c, Metric::PresentMode),
                    text(c, Metric::DroppedFrames),
                ]
            }),
            block(Kind::Cpu, &|c| {
                let mut items = vec![usage(c), temperature(c), threads(c)];
                items.extend(CPU_EXTRAS.map(|metric| text(c, metric)));
                items
            }),
            block(Kind::Gpu, &|c| {
                let mut items = vec![usage(c), temperature(c), memory(c)];
                items.extend(GPU_EXTRAS.map(|metric| text(c, metric)));
                items
            }),
            block(Kind::Memory, &|c| {
                let mut items = vec![memory(c)];
                items.extend(MEMORY_EXTRAS.map(|metric| text(c, metric)));
                items
            }),
            block(Kind::Disk, &|c| DISK_ITEMS.map(|m| text(c, m)).into()),
            block(Kind::Network, &|c| NETWORK_ITEMS.map(|m| text(c, m)).into()),
            block(Kind::Kernel, &|c| KERNEL_ITEMS.map(|m| text(c, m)).into()),
            block(Kind::Board, &|c| BOARD_ITEMS.map(|m| text(c, m)).into()),
            block(Kind::Windows, &|c| WINDOWS_ITEMS.map(|m| text(c, m)).into()),
            // A device is known by its name, such as "MX Master 3S".
            Block {
                title: Title::Name,
                ..block(Kind::Battery, &|c| vec![text(c, Metric::Battery)])
            },
            block(Kind::Program, &|c| {
                vec![
                    text(c, Metric::Executable),
                    text(c, Metric::FileVersion),
                    text(c, Metric::GraphicsApi),
                ]
            }),
            block(Kind::Spectrack, &|c| vec![text(c, Metric::FileVersion)]),
        ];
        let detected = blocks.iter().filter_map(|b| b.component).collect();
        Self {
            blocks,
            detected,
            bridge: Vec::new(),
        }
    }
}

/// The default blocks, built once: the menu asks `addable` for every row of
/// the [ + ] page at every frame.
fn default_blocks() -> &'static [Block] {
    static DEFAULTS: OnceLock<Vec<Block>> = OnceLock::new();
    DEFAULTS.get_or_init(|| Layout::default().blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items newer than `infos.png`, hidden at first.
    const EXTRAS: usize = CPU_EXTRAS.len()
        + GPU_EXTRAS.len()
        + MEMORY_EXTRAS.len()
        + DISK_ITEMS.len()
        + NETWORK_ITEMS.len()
        + KERNEL_ITEMS.len()
        + BOARD_ITEMS.len()
        + WINDOWS_ITEMS.len()
        + 1;

    #[test]
    fn a_frame_time_graph_is_drawn_only_while_shown_with_a_graph() {
        fn frame_time(layout: &mut Layout) -> &mut Item {
            let mut items = layout.blocks.iter_mut().flat_map(|b| b.items.iter_mut());
            items.find(|i| i.metric == Metric::FrameTime).unwrap()
        }
        let mut layout = Layout::default();
        assert!(layout.draws_frame_time_graph());
        frame_time(&mut layout).graph = Graph::None;
        assert!(!layout.draws_frame_time_graph());
        frame_time(&mut layout).graph = Graph::Line;
        frame_time(&mut layout).shown = false;
        assert!(!layout.draws_frame_time_graph());
    }

    #[test]
    fn default_shows_the_reference_metrics_once_each() {
        let layout = Layout::default();
        let shown: Vec<(Kind, Metric)> = layout
            .blocks
            .iter()
            .flat_map(|b| b.items.iter().map(|i| (i.component.kind, i.metric)))
            .collect();
        let kinds: Vec<Kind> = layout
            .blocks
            .iter()
            .map(|b| b.component.unwrap().kind)
            .collect();
        assert_eq!(
            kinds,
            [
                Kind::Frames,
                Kind::Cpu,
                Kind::Gpu,
                Kind::Memory,
                Kind::Disk,
                Kind::Network,
                Kind::Kernel,
                Kind::Board,
                Kind::Windows,
                Kind::Battery,
                Kind::Program,
                Kind::Spectrack
            ]
        );
        assert_eq!(shown.len(), 22 + EXTRAS);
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
        let mut expected = vec![
            Metric::DisplayLatency,
            Metric::ClickLatency,
            Metric::PcLatency,
            Metric::GpuBusy,
            Metric::PresentMode,
            Metric::DroppedFrames,
            Metric::ThreadUsage,
        ];
        expected.extend(CPU_EXTRAS);
        expected.extend(GPU_EXTRAS);
        expected.extend(MEMORY_EXTRAS);
        expected.extend(DISK_ITEMS);
        expected.extend(NETWORK_ITEMS);
        expected.extend(KERNEL_ITEMS);
        expected.extend(BOARD_ITEMS);
        expected.extend(WINDOWS_ITEMS);
        expected.push(Metric::Battery);
        expected.extend([
            Metric::Executable,
            Metric::FileVersion,
            Metric::GraphicsApi,
            Metric::FileVersion,
        ]);
        assert_eq!(hidden, expected);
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
        let components: Vec<Component> = layout.blocks.iter().flat_map(|b| b.component).collect();
        let first = Component::first;
        assert_eq!(
            components,
            [
                first(Kind::Frames),
                first(Kind::Cpu),
                first(Kind::Gpu),
                second,
                first(Kind::Memory),
                first(Kind::Disk),
                first(Kind::Network),
                first(Kind::Kernel),
                first(Kind::Board),
                first(Kind::Windows),
                first(Kind::Battery),
                first(Kind::Program),
                first(Kind::Spectrack)
            ]
        );
        // The new block starts from the defaults, not from the edited first
        // GPU, and its items read the second GPU.
        let mut defaults = Layout::default().blocks[2].items.clone();
        defaults.iter_mut().for_each(|item| item.component = second);
        assert_eq!(layout.blocks[3].items, defaults);
    }

    #[test]
    fn a_detected_component_with_no_block_of_its_kind_goes_last() {
        let mut layout = Layout::default();
        layout
            .blocks
            .retain(|b| b.component.unwrap().kind != Kind::Cpu);
        let second = Component {
            kind: Kind::Cpu,
            index: 1,
        };
        layout.add_detected(&[Component::first(Kind::Cpu), second]);
        assert_eq!(layout.blocks.last().unwrap().component, Some(second));
    }

    #[test]
    fn a_deleted_block_does_not_come_back() {
        let mut layout = Layout::default();
        layout.blocks.remove(1);
        let before = layout.clone();
        layout.add_detected(&[Component::first(Kind::Cpu)]);
        assert_eq!(layout, before);
    }

    #[test]
    fn compact_shows_less_than_the_reference_and_complete_everything() {
        let shown = |layout: &Layout| -> Vec<(Component, Metric)> {
            let items = layout.blocks.iter().flat_map(|b| &b.items);
            items
                .filter(|i| i.shown)
                .map(|i| (i.component, i.metric))
                .collect()
        };
        let (compact, detailed) = (shown(&Layout::compact()), shown(&Layout::default()));
        assert!(compact.len() < detailed.len());
        assert!(compact.iter().all(|item| detailed.contains(item)));
        let complete = Layout::complete();
        assert!(
            complete
                .blocks
                .iter()
                .flat_map(|b| &b.items)
                .all(|i| i.shown)
        );
        assert_eq!(complete.blocks.len(), Layout::default().blocks.len());
        // Every preset knows the same components, so none brings back a
        // block another deleted.
        assert_eq!(Layout::compact().detected, Layout::default().detected);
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

    #[test]
    fn a_category_is_offered_every_metric_it_lacks_even_of_deleted_blocks() {
        let mut layout = Layout::default();
        let second = Component {
            kind: Kind::Gpu,
            index: 1,
        };
        layout.add_detected(&[second]);
        let cpu = Component::first(Kind::Cpu);
        layout.blocks.push(Block {
            component: None,
            title: Title::Custom,
            custom_title: "Temps".into(),
            items: vec![Item::new(cpu, Metric::Temperature, Graph::None)],
        });
        layout.blocks.retain(|b| b.component.is_none());
        let offered = layout.addable(0);
        // The second GPU brings its 3 default items and its extras.
        assert_eq!(offered.len(), 22 + 3 - 1 + EXTRAS + GPU_EXTRAS.len());
        assert!(offered.iter().all(|item| item.shown));
        let has = |component, metric| {
            offered
                .iter()
                .any(|i| i.component == component && i.metric == metric)
        };
        assert!(has(second, Metric::Memory));
        assert!(has(cpu, Metric::ThreadUsage));
        assert!(!has(cpu, Metric::Temperature));
    }

    #[test]
    fn bridged_sensors_keep_their_place_and_come_last_in_the_plus() {
        let sensor = |key: &str, label: &str| BridgeSensor {
            key: key.into(),
            group: "AIDA64".into(),
            label: label.into(),
            value: 1.0,
            unit: String::new(),
        };
        let mut layout = Layout::default();
        layout.add_bridged(&[sensor("aida64:TCPU", "CPU"), sensor("aida64:FCPU", "Fan")]);
        layout.add_bridged(&[sensor("aida64:VCPU", "Vcore"), sensor("aida64:TCPU", "CPU")]);
        let keys: Vec<&str> = layout.bridge.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["aida64:TCPU", "aida64:FCPU", "aida64:VCPU"]);
        let first = Component {
            kind: Kind::Bridge,
            index: 0,
        };
        layout.blocks[1]
            .items
            .push(Item::new(first, Metric::Bridge, Graph::None));
        let offered = layout.addable(1);
        let bridged: Vec<(u16, Option<&str>)> = offered
            .iter()
            .filter(|i| i.component.kind == Kind::Bridge)
            .map(|i| (i.component.index, i.label.as_deref()))
            .collect();
        assert_eq!(bridged, [(1, Some("Fan")), (2, Some("Vcore"))]);
        assert_eq!(offered.last().unwrap().metric, Metric::Bridge);
    }
}
