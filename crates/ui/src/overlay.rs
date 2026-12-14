//! The in-game overlay, laid out after `infos.png`: a large FPS number, the
//! frame-time graph, then each component's block of rows, with a thin line
//! under the rows shown as bars. What is shown, and how, comes from the
//! `Layout`; a metric this machine cannot read is left out.

use crate::{Screen, width};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Style};
use spectrack_core::display::{Block, Graph, Item, Layout, Size, Title};
use spectrack_core::format::{self, MISSING};
use spectrack_core::i18n::Texts;
use spectrack_core::reading::{Component, Kind, Metric, Reading, Snapshot, Support, Value};
use spectrack_core::theme::{Rgb, Theme};
use spectrack_render::{GraphStyle, LARGE_SCALE, Primitive, TextSize};

/// Wide enough for the longest row, `VRAM  14.2 / 31.9 GB`, with room between
/// label and values as in `infos.png`.
pub(crate) const WIDTH: u16 = 30;
/// Right edge of the middle column (fps of the lows, usage percent).
const MIDDLE_END: u16 = 20;
/// A longer title would run into the middle column, so it gets its own row.
pub(crate) const LABEL_MAX: u16 = 12;
const GRAPH_ROWS: u16 = 2;
/// Threads per row of the text grid. Four `"10 100%"` cells with a column
/// between them need 31 columns, one more than `WIDTH`; the user chose three
/// per row with the `%` kept (2026-12-13).
const THREADS_PER_ROW: usize = 3;
const GRID_CELL: u16 = WIDTH / THREADS_PER_ROW as u16;

pub fn overlay(
    snapshot: &Snapshot,
    layout: &Layout,
    theme: &Theme,
    texts: &Texts,
    settings_key: &str,
) -> Screen {
    let lines: Vec<Line> = layout
        .blocks
        .iter()
        .flat_map(|block| block_lines(block, snapshot, theme, texts))
        .collect();
    let height = lines.iter().map(Line::height).sum::<u16>() + 1;
    let mut buffer = Buffer::empty(Rect::new(0, 0, WIDTH, height));
    let mut primitives = Vec::new();
    let mut y = 0;
    for line in &lines {
        line.draw(&mut buffer, &mut primitives, y, theme);
        y += line.height();
    }
    let hint = texts
        .get("overlay.settings_hint")
        .replace("{key}", settings_key);
    primitives.push(Primitive::Text {
        area: Rect::new(0, y, WIDTH, 1),
        text: hint,
        color: color(theme.text),
        size: TextSize::Small,
    });
    Screen { buffer, primitives }
}

/// A value placed in the row: one column, both, or across both as one text.
enum Slots {
    One(String),
    Two(String, String),
    Wide(String),
}

#[derive(Default)]
struct Row {
    label: String,
    middle: Option<(String, Rgb)>,
    right: Option<(String, Rgb)>,
    bar: Option<Vec<(f32, Color)>>,
    fill: Option<Vec<(f32, Color)>>,
}

enum Line {
    /// The FPS, frame generation's fps and the frame time.
    Header {
        /// The FPS, its color and the unit after it.
        fps: Option<(String, Rgb, String)>,
        large: bool,
        generated: Option<String>,
        frame_time: Option<(String, Rgb)>,
    },
    /// One or more series over the same area, on one scale: from zero to the
    /// given top, such as 100 for a percent, else to the largest value of
    /// any of them.
    Graph(Vec<(Vec<f32>, Rgb)>, GraphStyle, Option<f32>),
    /// Per-thread usage as text, `THREADS_PER_ROW` to a row, with a usage fill
    /// in the second color behind each cell when there is one.
    Grid(Vec<f32>, Rgb, Option<Rgb>),
    Title(String),
    Row(Row),
}

impl Line {
    fn height(&self) -> u16 {
        match self {
            Line::Graph(..) => GRAPH_ROWS,
            Line::Grid(values, ..) => values.len().div_ceil(THREADS_PER_ROW).max(1) as u16,
            Line::Header {
                fps: Some(_),
                large: true,
                ..
            } => LARGE_SCALE as u16,
            _ => 1,
        }
    }

    fn draw(&self, buffer: &mut Buffer, primitives: &mut Vec<Primitive>, y: u16, theme: &Theme) {
        match self {
            Line::Header {
                fps,
                large,
                generated,
                frame_time,
            } => {
                let text_y = y + self.height() - 1;
                if let Some((text, rgb)) = frame_time {
                    put_right(buffer, 0, WIDTH, text_y, text, *rgb);
                }
                primitives.extend(draw_fps(buffer, y, text_y, fps, *large, generated, theme));
            }
            Line::Graph(series, style, top) => {
                let area = Rect::new(0, y, WIDTH, self.height());
                primitives.extend(draw_graphs(area, series, *style, *top));
            }
            Line::Grid(values, rgb, fill) => {
                primitives.extend(draw_grid(buffer, y, values, (*rgb, *fill), theme))
            }
            Line::Title(text) => put(buffer, 0, y, text, theme.strong),
            Line::Row(row) => primitives.extend(draw_row(buffer, y, row, theme)),
        }
    }
}

/// The FPS with frame generation's fps and "fps" after it on the header's
/// bottom row. A large FPS is a primitive over the grid; a normal one is
/// grid text.
fn draw_fps(
    buffer: &mut Buffer,
    y: u16,
    text_y: u16,
    fps: &Option<(String, Rgb, String)>,
    large: bool,
    generated: &Option<String>,
    theme: &Theme,
) -> Option<Primitive> {
    let (fps, rgb, unit) = fps.as_ref()?;
    let scale = if large { LARGE_SCALE as u16 } else { 1 };
    let fps_width = width(fps) * scale;
    let mut x = fps_width + 1;
    if let Some(generated) = generated {
        put(buffer, x, text_y, generated, theme.frame_generation);
        x += width(generated) + 1;
    }
    put(buffer, x, text_y, unit, theme.text);
    if !large {
        put(buffer, 0, text_y, fps, *rgb);
        return None;
    }
    Some(Primitive::Text {
        area: Rect::new(0, y, fps_width, scale),
        text: fps.clone(),
        color: color(*rgb),
        size: TextSize::Large,
    })
}

/// A value wider than the room after the label, or after the middle value,
/// is cut at its end rather than written over them: PresentMon's "Hardware
/// Composed: Independent Flip" is wider than the overlay.
fn draw_row(buffer: &mut Buffer, y: u16, row: &Row, theme: &Theme) -> Vec<Primitive> {
    put(buffer, 0, y, &row.label, theme.text);
    let mut start = width(&row.label) + 1;
    if let Some((text, rgb)) = &row.middle {
        put_right(buffer, start, MIDDLE_END, y, text, *rgb);
        start = MIDDLE_END + 1;
    }
    if let Some((text, rgb)) = &row.right {
        put_right(buffer, start, WIDTH, y, text, *rgb);
    }
    let area = Rect::new(0, y, WIDTH, 1);
    let fill = row
        .fill
        .clone()
        .map(|segments| Primitive::Fill { area, segments });
    let line = row.bar.clone().map(|segments| Primitive::Line {
        area,
        segments,
        track: color(theme.track),
    });
    fill.into_iter().chain(line).collect()
}

/// The shown items of a block that this machine can read, as the lines they
/// fill.
fn block_lines(block: &Block, snapshot: &Snapshot, theme: &Theme, texts: &Texts) -> Vec<Line> {
    let Some(component) = block.component else {
        return category_lines(block, snapshot, theme, texts);
    };
    // A metric added from another component keeps that component's label.
    block
        .items
        .chunk_by(|a, b| a.component == b.component)
        .flat_map(|run| {
            let part = match run[0].component == component {
                true => Block {
                    items: run.to_vec(),
                    ..block.clone()
                },
                false => short_block(run),
            };
            component_lines(&part, run[0].component, snapshot, theme, texts)
        })
        .collect()
}

/// Items of one component as a block titled with its short name.
fn short_block(run: &[Item]) -> Block {
    Block {
        component: Some(run[0].component),
        title: Title::Short,
        custom_title: String::new(),
        items: run.to_vec(),
    }
}

/// The rows of items that all read `component`.
fn component_lines(
    block: &Block,
    component: Component,
    snapshot: &Snapshot,
    theme: &Theme,
    texts: &Texts,
) -> Vec<Line> {
    let shown: Vec<(&Item, &Reading)> = block
        .items
        .iter()
        .filter(|item| item.shown)
        .filter_map(|item| Some((item, snapshot.reading(item.component, item.metric)?)))
        .filter(|(_, reading)| reading.support == Support::Yes)
        .collect();
    if component.kind == Kind::Frames {
        return frame_lines(&shown, theme, texts);
    }
    // Else a block with every metric hidden would still show its title.
    if shown.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut label = title(block, snapshot, texts);
    // Every program row has its own label, so the name heads them on its own.
    let own_line = component.kind == Kind::Program && !label.is_empty();
    if own_line {
        lines.push(Line::Title(std::mem::take(&mut label)));
    } else if width(&label) > LABEL_MAX {
        // A name too long for the label column heads the block, and the
        // short name labels its rows, so their values stay in the columns
        // of the other blocks (user ruling, 2026-12-14).
        let short = short_title(component, snapshot, texts);
        lines.push(Line::Title(std::mem::replace(&mut label, short)));
    }
    let mut row: Option<Row> = None;
    for (item, reading) in shown {
        if item.metric == Metric::ThreadUsage {
            lines.extend(row.take().map(Line::Row));
            lines.push(thread_line(item, reading, theme));
            continue;
        }
        let item_label = item
            .label
            .as_deref()
            .or_else(|| own_label(item.component, item.metric, texts))
            .unwrap_or(&label);
        place(
            &mut lines, &mut row, item_label, item, reading, theme, texts,
        );
    }
    lines.extend(row.map(Line::Row));
    lines
}

/// A category the user made: its name on its own line, then each run of its
/// items from one component drawn as that component's block, so each row is
/// labeled with the component's short name (2026-12-13).
fn category_lines(block: &Block, snapshot: &Snapshot, theme: &Theme, texts: &Texts) -> Vec<Line> {
    let mut lines: Vec<Line> = block
        .items
        .chunk_by(|a, b| a.component == b.component)
        .flat_map(|run| {
            component_lines(&short_block(run), run[0].component, snapshot, theme, texts)
        })
        .collect();
    if !lines.is_empty() && !block.custom_title.is_empty() {
        lines.insert(0, Line::Title(block.custom_title.clone()));
    }
    lines
}

/// Puts the item in the open row when it shares the row's label and fits,
/// else starts a new row; a graph closes the row it belongs to.
fn place(
    lines: &mut Vec<Line>,
    row: &mut Option<Row>,
    label: &str,
    item: &Item,
    reading: &Reading,
    theme: &Theme,
    texts: &Texts,
) {
    let value_rgb = item.color.unwrap_or(theme.value);
    let slots = slots(reading, texts);
    let fits = row
        .as_ref()
        .is_some_and(|r| r.label == label && fits(r, &slots));
    if !fits {
        lines.extend(row.take().map(Line::Row));
    }
    let open = row.get_or_insert_with(|| Row {
        label: label.to_string(),
        ..Row::default()
    });
    match slots {
        Slots::One(text) if open.middle.is_none() => open.middle = Some((text, value_rgb)),
        Slots::One(text) | Slots::Wide(text) => open.right = Some((text, value_rgb)),
        Slots::Two(middle, right) => {
            open.middle = Some((middle, value_rgb));
            open.right = Some((right, value_rgb));
        }
    }
    add_graph(lines, row, item.graph, reading, theme);
}

/// A usage line or fill goes with the open row; a graph closes it and takes
/// the lines under it.
fn add_graph(
    lines: &mut Vec<Line>,
    row: &mut Option<Row>,
    graph: Graph,
    reading: &Reading,
    theme: &Theme,
) {
    let accent = accent(reading.component.kind, theme);
    let Some(open) = row.as_mut() else {
        return;
    };
    match graph {
        // Stacked bars are only offered for per-thread usage: `thread_line`.
        Graph::None | Graph::StackedBars => {}
        Graph::UsageLine => {
            open.bar.get_or_insert_with(|| bar(reading, accent, theme));
        }
        Graph::UsageFill => {
            open.fill.get_or_insert_with(|| bar(reading, accent, theme));
        }
        Graph::Bars | Graph::Line => {
            lines.extend(row.take().map(Line::Row));
            let style = graph_style(graph);
            let top = matches!(reading.metric, Metric::Usage | Metric::Memory).then_some(100.0);
            lines.push(Line::Graph(
                vec![(reading.history.clone(), accent)],
                style,
                top,
            ));
        }
    }
}

/// Per-thread usage in the form the item picks; the values are percents.
fn thread_line(item: &Item, reading: &Reading, theme: &Theme) -> Line {
    let values = match &reading.value {
        Some(Value::List(values)) => values.clone(),
        _ => Vec::new(),
    };
    let accent = accent(reading.component.kind, theme);
    let rgb = item.color.unwrap_or(theme.value);
    match item.graph {
        Graph::Bars => {
            let fractions = values.iter().map(|value| value / 100.0).collect();
            Line::Graph(vec![(fractions, accent)], GraphStyle::Columns, Some(1.0))
        }
        Graph::StackedBars => Line::Grid(values, rgb, Some(accent)),
        _ => Line::Grid(values, rgb, None),
    }
}

/// Each thread's number, then its usage right-aligned in its cell. The first
/// column of a cell stays blank so neighbours and their fills never touch.
/// No value at all shows a dash.
fn draw_grid(
    buffer: &mut Buffer,
    y: u16,
    values: &[f32],
    (rgb, fill): (Rgb, Option<Rgb>),
    theme: &Theme,
) -> Vec<Primitive> {
    if values.is_empty() {
        put(buffer, 0, y, MISSING, rgb);
    }
    let mut fills = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let x = (index % THREADS_PER_ROW) as u16 * GRID_CELL;
        let row = y + (index / THREADS_PER_ROW) as u16;
        put(buffer, x + 1, row, &format!("{index:>2}"), theme.text);
        let text = with_unit(format::whole(Some(*value)), "%");
        put_right(buffer, x, x + GRID_CELL, row, &text, rgb);
        fills.extend(fill.map(|accent| Primitive::Fill {
            area: Rect::new(x + 1, row, GRID_CELL - 1, 1),
            segments: vec![(value / 100.0, color(accent))],
        }));
    }
    fills
}

fn graph_style(graph: Graph) -> GraphStyle {
    if graph == Graph::Line {
        GraphStyle::Line
    } else {
        GraphStyle::Bars
    }
}

fn fits(row: &Row, slots: &Slots) -> bool {
    match slots {
        Slots::One(_) => row.right.is_none(),
        Slots::Two(..) | Slots::Wide(_) => row.middle.is_none() && row.right.is_none(),
    }
}

/// The FPS header, its graph and the rows of the lows.
fn frame_lines(shown: &[(&Item, &Reading)], theme: &Theme, texts: &Texts) -> Vec<Line> {
    let find = |metric| shown.iter().find(|(item, _)| item.metric == metric);
    let fps = find(Metric::Fps).map(|(item, reading)| {
        let text = format::whole(number(reading));
        let unit = texts.get("overlay.fps").to_string();
        (text, item.color.unwrap_or(theme.strong), unit)
    });
    let large = find(Metric::Fps).is_some_and(|(item, _)| item.size == Size::Large);
    let generated = find(Metric::FrameGeneration)
        .and_then(|(_, reading)| number(reading))
        .map(|fps| format!("({})", format::whole(Some(fps))));
    let frame_time = find(Metric::FrameTime).map(|(item, reading)| {
        let text = with_unit(format::one_decimal(number(reading)), " ms");
        (text, item.color.unwrap_or(theme.value))
    });
    let mut lines = Vec::new();
    if fps.is_some() || frame_time.is_some() {
        lines.push(Line::Header {
            fps,
            large,
            generated,
            frame_time,
        });
    }
    if let Some((item, reading)) =
        find(Metric::FrameTime).filter(|(item, _)| matches!(item.graph, Graph::Bars | Graph::Line))
    {
        let style = graph_style(item.graph);
        // Generated frames as a second series (experimental, 2026-12-14),
        // while frame generation's fps is shown.
        let generated = find(Metric::FrameGeneration)
            .map(|(_, reading)| (reading.history.clone(), theme.frame_generation))
            .filter(|(history, _)| !history.is_empty());
        let series = std::iter::once((reading.history.clone(), theme.graph)).chain(generated);
        lines.push(Line::Graph(series.collect(), style, None));
    }
    for (item, reading) in shown {
        let own = own_label(reading.component, item.metric, texts);
        if let Some(label) = own.map(|own| item.label.as_deref().unwrap_or(own)) {
            let mut row = None;
            place(&mut lines, &mut row, label, item, reading, theme, texts);
            lines.extend(row.map(Line::Row));
        }
    }
    lines
}

/// The block's name on screen; a missing detected name falls back to the
/// short one.
/// With several components of a kind, the short name is numbered from 1,
/// "GPU1" and "GPU2", so each block says which one it is.
/// A category shows the name it was given.
pub(crate) fn title(block: &Block, snapshot: &Snapshot, texts: &Texts) -> String {
    let Some(component) = block.component else {
        return block.custom_title.clone();
    };
    let short = || short_title(component, snapshot, texts);
    match &block.title {
        Title::Short => short(),
        Title::Name => snapshot.name(component).map_or_else(short, str::to_string),
        Title::Custom if block.custom_title.is_empty() => short(),
        Title::Custom => block.custom_title.clone(),
        Title::Hidden => String::new(),
    }
}

fn short_title(component: Component, snapshot: &Snapshot, texts: &Texts) -> String {
    let several = snapshot
        .components()
        .iter()
        .any(|other| other.kind == component.kind && *other != component);
    match short_name(component, texts) {
        name if several => format!("{name}{}", component.index + 1),
        name => name.to_string(),
    }
}

fn short_name(component: Component, texts: &Texts) -> &str {
    match component.kind {
        Kind::Frames => "",
        Kind::Cpu => texts.get("overlay.cpu"),
        Kind::Gpu => texts.get("overlay.gpu"),
        Kind::Memory => texts.get("overlay.ram"),
        Kind::Disk => texts.get("overlay.disk"),
        Kind::Network => texts.get("overlay.network"),
        Kind::Kernel => texts.get("overlay.kernel"),
        Kind::Board => texts.get("overlay.board"),
        Kind::Windows => texts.get("overlay.windows"),
        Kind::Battery => texts.get("overlay.battery"),
        Kind::Bridge => texts.get("overlay.bridge"),
        Kind::Program => texts.get("overlay.program"),
        Kind::Spectrack => texts.get("overlay.spectrack"),
    }
}

/// Metrics whose row carries their own label instead of the block's.
fn own_label(component: Component, metric: Metric, texts: &Texts) -> Option<&str> {
    match (component.kind, metric) {
        (_, Metric::Low1) => Some(texts.get("overlay.low_1")),
        (_, Metric::Low01) => Some(texts.get("overlay.low_01")),
        (_, Metric::DisplayLatency) => Some(texts.get("overlay.display_latency")),
        (_, Metric::ClickLatency) => Some(texts.get("overlay.click_latency")),
        (_, Metric::PcLatency) => Some(texts.get("overlay.pc_latency")),
        (_, Metric::GpuBusy) => Some(texts.get("overlay.gpu_busy")),
        (_, Metric::PresentMode) => Some(texts.get("overlay.present_mode")),
        (_, Metric::DroppedFrames) => Some(texts.get("overlay.dropped_frames")),
        (Kind::Gpu, Metric::Memory) => Some(texts.get("overlay.vram")),
        (Kind::Program, Metric::Executable) => Some(texts.get("overlay.executable")),
        (Kind::Program, Metric::FileVersion) => Some(texts.get("overlay.version")),
        (Kind::Program, Metric::GraphicsApi) => Some(texts.get("overlay.api")),
        (_, Metric::CcdTemperature) => Some(texts.get("overlay.ccd")),
        (_, Metric::Ppt) => Some(texts.get("overlay.ppt")),
        (_, Metric::Tdc) => Some(texts.get("overlay.tdc")),
        (_, Metric::Edc) => Some(texts.get("overlay.edc")),
        (_, Metric::FabricClock) => Some(texts.get("overlay.fabric_clock")),
        (_, Metric::UncoreClock) => Some(texts.get("overlay.uncore_clock")),
        (_, Metric::CommitCharge) => Some(texts.get("overlay.commit")),
        (_, Metric::GameMemory) => Some(texts.get("overlay.game_ram")),
        (_, metric) => gpu_label_key(metric)
            .or_else(|| system_label_key(metric))
            .map(|key| texts.get(key)),
    }
}

/// The same for disks, the network and the kernel; a routine's time and
/// its driver share the row.
fn system_label_key(metric: Metric) -> Option<&'static str> {
    let key = match metric {
        Metric::GameHardFaults => "overlay.hard_faults",
        Metric::GameDiskRead => "overlay.game_read",
        Metric::GameDiskWrite => "overlay.game_write",
        Metric::DiskResponse => "overlay.response",
        Metric::GameSent => "overlay.game_sent",
        Metric::GameReceived => "overlay.game_received",
        Metric::Ping => "overlay.ping",
        Metric::Jitter => "overlay.jitter",
        Metric::PacketLoss => "overlay.packet_loss",
        Metric::DpcLatency | Metric::DpcDriver => "overlay.dpc",
        Metric::IsrLatency | Metric::IsrDriver => "overlay.isr",
        Metric::BoardTemperatures => "overlay.temperatures",
        Metric::DimmTemperatures => "overlay.dimms",
        Metric::ContextSwitches => "overlay.context_switches",
        Metric::ProcessorQueue => "overlay.processor_queue",
        Metric::DpcTime => "overlay.dpc_time",
        Metric::InterruptTime => "overlay.interrupt_time",
        Metric::PagingRate => "overlay.paging",
        Metric::StandbyMemory => "overlay.standby",
        _ => return None,
    };
    Some(key)
}

/// Metrics that share a key share a row when they fit, such as the bus
/// percent and its MB/s.
fn gpu_label_key(metric: Metric) -> Option<&'static str> {
    let key = match metric {
        Metric::MemoryControllerUsage => "overlay.memory_controller",
        Metric::EncoderUsage => "overlay.encoder",
        Metric::DecoderUsage => "overlay.decoder",
        Metric::BusUsage | Metric::BusThroughput => "overlay.bus",
        Metric::CoreClock => "overlay.core_clock",
        Metric::MemoryClock => "overlay.memory_clock",
        Metric::Power | Metric::PowerLimit => "overlay.power",
        Metric::Limiters => "overlay.limiters",
        Metric::FanSpeed | Metric::FanRpm => "overlay.fans",
        Metric::PcieLink => "overlay.pcie",
        Metric::PcieReplays => "overlay.pcie_replays",
        Metric::EccErrors => "overlay.ecc",
        Metric::Hotspot => "overlay.hotspot",
        Metric::MemoryJunction => "overlay.memory_junction",
        Metric::CoreVoltage => "overlay.core_voltage",
        Metric::Engine3d => "overlay.engine_3d",
        Metric::EngineCompute => "overlay.engine_compute",
        Metric::EngineCopy => "overlay.engine_copy",
        Metric::EngineDecode => "overlay.engine_decode",
        Metric::EngineEncode => "overlay.engine_encode",
        Metric::GameEngine3d => "overlay.game_engine_3d",
        Metric::GameEngineCompute => "overlay.game_engine_compute",
        Metric::GameEngineCopy => "overlay.game_engine_copy",
        Metric::GameEngineDecode => "overlay.game_engine_decode",
        Metric::GameEngineEncode => "overlay.game_engine_encode",
        Metric::GameSharedMemory => "overlay.shared_memory",
        _ => return None,
    };
    Some(key)
}

fn number(reading: &Reading) -> Option<f32> {
    match reading.value {
        Some(Value::Number(value)) => Some(value),
        _ => None,
    }
}

fn slots(reading: &Reading, texts: &Texts) -> Slots {
    match (reading.metric, &reading.value) {
        (Metric::Low1 | Metric::Low01, _) => {
            let fps = number(reading);
            let frame_time = format::frame_time_of_fps(fps);
            Slots::Two(
                with_unit(
                    format::whole(fps),
                    &format!(" {}", texts.get("overlay.fps")),
                ),
                with_unit(format::one_decimal(frame_time), " ms"),
            )
        }
        (_, Some(Value::Ratio { used, total, .. })) => {
            Slots::Wide(format!("{} GB", format::pair(Some(*used), Some(*total))))
        }
        (Metric::Memory, None) => Slots::Wide(format!("{} GB", format::pair(None, None))),
        (Metric::Temperature, _) => Slots::One(with_unit(format::whole(number(reading)), " °C")),
        (
            Metric::DisplayLatency | Metric::ClickLatency | Metric::PcLatency | Metric::GpuBusy,
            _,
        ) => Slots::Wide(with_unit(format::one_decimal(number(reading)), " ms")),
        (Metric::DroppedFrames | Metric::PcieReplays | Metric::EccErrors, _) => {
            Slots::Wide(format::whole(number(reading)))
        }
        (
            Metric::CoreClock | Metric::MemoryClock | Metric::FabricClock | Metric::UncoreClock,
            _,
        ) => Slots::Wide(with_unit(format::whole(number(reading)), " MHz")),
        (Metric::Power | Metric::Ppt, _) => {
            Slots::Wide(with_unit(format::whole(number(reading)), " W"))
        }
        (Metric::Tdc | Metric::Edc, _) => {
            Slots::Wide(with_unit(format::whole(number(reading)), " A"))
        }
        (Metric::Hotspot | Metric::MemoryJunction, _) => {
            Slots::Wide(with_unit(format::whole(number(reading)), " °C"))
        }
        (Metric::CoreVoltage, _) => {
            let volts = number(reading).map_or_else(|| MISSING.to_string(), |v| format!("{v:.3}"));
            Slots::Wide(with_unit(volts, " V"))
        }
        (Metric::BusThroughput, _) => {
            Slots::Wide(with_unit(format::whole(number(reading)), " MB/s"))
        }
        (Metric::CcdTemperature | Metric::BoardTemperatures | Metric::DimmTemperatures, value) => {
            Slots::Wide(each(value, "", " °C"))
        }
        (Metric::GameSharedMemory | Metric::GameMemory, _) => {
            Slots::Wide(with_unit(format::one_decimal(number(reading)), " GB"))
        }
        (Metric::FanSpeed, value) => Slots::Wide(each(value, "%", "")),
        (Metric::FanRpm, value) => Slots::Wide(each(value, "", " rpm")),
        (Metric::Limiters, Some(Value::Labels(keys))) => Slots::Wide(
            keys.iter()
                .map(|key| texts.get(key))
                .collect::<Vec<_>>()
                .join("/"),
        ),
        (
            Metric::Executable
            | Metric::FileVersion
            | Metric::GraphicsApi
            | Metric::PresentMode
            | Metric::PcieLink
            | Metric::Limiters
            | Metric::Bridge,
            value,
        ) => Slots::Wide(match value {
            Some(Value::Text(text)) => text.clone(),
            _ => MISSING.to_string(),
        }),
        _ => system_slots(reading)
            .unwrap_or_else(|| Slots::One(with_unit(format::whole(number(reading)), "%"))),
    }
}

fn system_slots(reading: &Reading) -> Option<Slots> {
    let value = number(reading);
    let slots = match reading.metric {
        Metric::GameHardFaults | Metric::ContextSwitches | Metric::PagingRate => {
            Slots::Wide(with_unit(format::whole(value), "/s"))
        }
        Metric::GameDiskRead | Metric::GameDiskWrite => {
            Slots::Wide(with_unit(format::one_decimal(value), " MB/s"))
        }
        Metric::DiskResponse => Slots::Wide(with_unit(format::one_decimal(value), " ms")),
        Metric::GameSent | Metric::GameReceived => {
            Slots::Wide(with_unit(format::whole(value), " KB/s"))
        }
        Metric::Ping | Metric::Jitter => Slots::Wide(with_unit(format::whole(value), " ms")),
        Metric::PacketLoss => Slots::Wide(with_unit(format::one_decimal(value), "%")),
        Metric::DpcTime | Metric::InterruptTime => {
            Slots::One(with_unit(format::one_decimal(value), "%"))
        }
        Metric::ProcessorQueue => Slots::One(format::whole(value)),
        Metric::StandbyMemory => Slots::One(with_unit(format::one_decimal(value), " GB")),
        Metric::DpcLatency | Metric::IsrLatency => {
            Slots::One(with_unit(format::whole(value), " µs"))
        }
        Metric::DpcDriver | Metric::IsrDriver => Slots::Wide(match &reading.value {
            Some(Value::Text(text)) => text.clone(),
            _ => MISSING.to_string(),
        }),
        _ => return None,
    };
    Some(slots)
}

/// The colored segments of the line under a row or of its fill. For a GPU's
/// memory, the game's share first, then other processes, as in `infos.png`.
fn bar(reading: &Reading, accent: Rgb, theme: &Theme) -> Vec<(f32, Color)> {
    let segments: Vec<(Option<f32>, Rgb)> = match reading.value {
        Some(Value::Ratio {
            used,
            total,
            part: Some(game),
        }) => vec![
            (format::fraction(Some(game), Some(total)), theme.vram_game),
            (
                format::fraction(Some(used - game), Some(total)),
                theme.vram_other,
            ),
        ],
        Some(Value::Ratio { used, total, .. }) => {
            vec![(format::fraction(Some(used), Some(total)), accent)]
        }
        _ => vec![(format::fraction(number(reading), Some(100.0)), accent)],
    };
    segments
        .into_iter()
        .filter_map(|(fraction, rgb)| Some((fraction?, color(rgb))))
        .collect()
}

fn accent(kind: Kind, theme: &Theme) -> Rgb {
    match kind {
        Kind::Frames => theme.graph,
        Kind::Cpu => theme.cpu,
        Kind::Gpu => theme.gpu,
        Kind::Memory => theme.ram,
        // Disks, network, kernel, board, Windows' counters and bridged sensors have no
        // accent in `infos.png`; program texts take no line or graph.
        Kind::Disk
        | Kind::Network
        | Kind::Kernel
        | Kind::Board
        | Kind::Windows
        | Kind::Battery
        | Kind::Bridge
        | Kind::Program
        | Kind::Spectrack => theme.value,
    }
}

fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

/// Each value of a list, such as every fan, whole and side by side.
fn each(value: &Option<Value>, unit: &str, suffix: &str) -> String {
    match value {
        Some(Value::List(values)) if !values.is_empty() => {
            let parts: Vec<String> = values
                .iter()
                .map(|v| format!("{}{unit}", format::whole(Some(*v))))
                .collect();
            format!("{}{suffix}", parts.join(" "))
        }
        _ => MISSING.to_string(),
    }
}

fn with_unit(value: String, unit: &str) -> String {
    if value == MISSING {
        value
    } else {
        format!("{value}{unit}")
    }
}

fn put(buffer: &mut Buffer, x: u16, y: u16, text: &str, rgb: Rgb) {
    buffer.set_string(x, y, text, Style::new().fg(color(rgb)));
}

/// `text` ending at `end`, cut to start no earlier than `start`.
fn put_right(buffer: &mut Buffer, start: u16, end: u16, y: u16, text: &str, rgb: Rgb) {
    let room = end.saturating_sub(start);
    let shown = width(text).min(room);
    let style = Style::new().fg(color(rgb));
    buffer.set_stringn(end - shown, y, text, usize::from(shown), style);
}

/// Each value as a fraction of the largest, so spikes reach the top.
/// Every series on the same scale, so a second series compares with the
/// first.
fn draw_graphs(
    area: Rect,
    series: &[(Vec<f32>, Rgb)],
    style: GraphStyle,
    top: Option<f32>,
) -> Vec<Primitive> {
    let top = top.unwrap_or_else(|| {
        series
            .iter()
            .flat_map(|(values, _)| values.iter().copied())
            .fold(0.0, f32::max)
    });
    series
        .iter()
        .map(|(values, rgb)| Primitive::Graph {
            area,
            heights: graph_heights(values, top),
            color: color(*rgb),
            style,
        })
        .collect()
}

fn graph_heights(values: &[f32], top: f32) -> Vec<f32> {
    if top <= 0.0 {
        return Vec::new();
    }
    values.iter().map(|t| t / top).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectrack_core::i18n::Language;

    fn component(kind: Kind) -> Component {
        Component::first(kind)
    }

    fn reading(kind: Kind, metric: Metric, value: Option<Value>) -> Reading {
        Reading {
            component: component(kind),
            metric,
            support: Support::Yes,
            value,
            history: Vec::new(),
        }
    }

    fn number(kind: Kind, metric: Metric, value: f32) -> Reading {
        reading(kind, metric, Some(Value::Number(value)))
    }

    fn ratio(kind: Kind, used: f32, total: f32, part: Option<f32>) -> Reading {
        let value = Value::Ratio { used, total, part };
        reading(kind, Metric::Memory, Some(value))
    }

    fn sample() -> Snapshot {
        let frame_time = Reading {
            history: vec![10.0, 20.0, 15.0],
            ..number(Kind::Frames, Metric::FrameTime, 16.78)
        };
        Snapshot {
            names: vec![(component(Kind::Cpu), "AMD Ryzen 7 9800X3D".into())],
            readings: vec![
                number(Kind::Frames, Metric::Fps, 59.6),
                number(Kind::Frames, Metric::FrameGeneration, 119.4),
                frame_time,
                number(Kind::Frames, Metric::Low1, 48.0),
                number(Kind::Frames, Metric::Low01, 41.0),
                number(Kind::Cpu, Metric::Usage, 37.0),
                number(Kind::Cpu, Metric::Temperature, 62.0),
                number(Kind::Gpu, Metric::Usage, 98.0),
                number(Kind::Gpu, Metric::Temperature, 71.0),
                ratio(Kind::Gpu, 7.2, 12.0, Some(6.0)),
                ratio(Kind::Memory, 14.2, 31.9, None),
            ],
        }
    }

    #[test]
    fn a_value_too_wide_for_its_row_is_cut_after_the_label() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, WIDTH, 1));
        let rgb = Rgb(1, 2, 3);
        let row = Row {
            label: "mode".into(),
            middle: None,
            right: Some(("Hardware Composed: Independent Flip".into(), rgb)),
            bar: None,
            fill: None,
        };
        draw_row(&mut buffer, 0, &row, &Theme::default());
        let text: String = (0..WIDTH).map(|x| buffer[(x, 0)].symbol()).collect();
        assert_eq!(text, "mode Hardware Composed: Indepe");
        let row = Row {
            middle: Some(("99%".into(), rgb)),
            right: Some(("a-very-long-driver.sys".into(), rgb)),
            ..row
        };
        let mut buffer = Buffer::empty(Rect::new(0, 0, WIDTH, 1));
        draw_row(&mut buffer, 0, &row, &Theme::default());
        let text: String = (0..WIDTH).map(|x| buffer[(x, 0)].symbol()).collect();
        assert_eq!(text, "mode             99% a-very-lo");
    }

    fn screen_of(snapshot: &Snapshot, layout: &Layout) -> Screen {
        let texts = Texts::load(Language::En);
        overlay(snapshot, layout, &Theme::default(), &texts, "F10")
    }

    fn screen(snapshot: &Snapshot) -> Screen {
        screen_of(snapshot, &Layout::default())
    }

    fn row(screen: &Screen, y: u16) -> String {
        (0..screen.buffer.area.width)
            .map(|x| screen.buffer[(x, y)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn lines(screen: &Screen) -> Vec<&Vec<(f32, Color)>> {
        let lines = screen.primitives.iter().filter_map(|p| match p {
            Primitive::Line { segments, .. } => Some(segments),
            _ => None,
        });
        lines.collect()
    }

    #[test]
    fn rows_follow_the_reference_order_in_the_chosen_language() {
        let screen = screen(&sample());
        assert!(row(&screen, 1).starts_with("     (119) fps"));
        assert!(row(&screen, 1).ends_with("16.8 ms"));
        assert_eq!(
            row(&screen, 4),
            format!("1% low{}48 fps{}20.8 ms", " ".repeat(8), " ".repeat(3))
        );
        assert!(row(&screen, 5).starts_with("0.1% low"));
        assert_eq!(
            row(&screen, 6),
            format!("CPU{}37%{}62 °C", " ".repeat(14), " ".repeat(5))
        );
        assert!(row(&screen, 7).starts_with("GPU"));
        assert!(row(&screen, 8).starts_with("VRAM"));
        assert_eq!(
            row(&screen, 9),
            format!("RAM{}14.2 / 31.9 GB", " ".repeat(13))
        );
        assert_eq!(row(&screen, 10), "");
    }

    #[test]
    fn a_category_heads_its_rows_and_labels_each_with_its_component() {
        let item = |kind, metric| Item::new(component(kind), metric, Graph::None);
        let category = Block {
            component: None,
            title: Title::Custom,
            custom_title: "Temps".into(),
            items: vec![
                item(Kind::Cpu, Metric::Usage),
                item(Kind::Cpu, Metric::Temperature),
                item(Kind::Gpu, Metric::Temperature),
            ],
        };
        let layout = Layout {
            blocks: vec![category],
            detected: Vec::new(),
            bridge: Vec::new(),
        };
        let screen = screen_of(&sample(), &layout);
        assert_eq!(row(&screen, 0), "Temps");
        assert_eq!(
            row(&screen, 1),
            format!("CPU{}37%{}62 °C", " ".repeat(14), " ".repeat(5))
        );
        assert_eq!(row(&screen, 2), format!("GPU{}71 °C", " ".repeat(12)));
        assert_eq!(row(&screen, 3), "");
    }

    #[test]
    fn a_metric_added_to_another_component_s_block_keeps_its_own_label() {
        let mut layout = Layout::default();
        let gpu_temperature = layout.blocks[2].items[1].clone();
        layout.blocks[1].items.push(gpu_temperature);
        layout.blocks.truncate(2);
        layout.blocks.remove(0);
        let screen = screen_of(&sample(), &layout);
        assert_eq!(
            row(&screen, 0),
            format!("CPU{}37%{}62 °C", " ".repeat(14), " ".repeat(5))
        );
        assert_eq!(row(&screen, 1), format!("GPU{}71 °C", " ".repeat(12)));
        assert_eq!(row(&screen, 2), "");
    }

    fn text_of_size(screen: &Screen, wanted: TextSize) -> Option<&str> {
        screen.primitives.iter().find_map(|p| match p {
            Primitive::Text { text, size, .. } if *size == wanted => Some(text.as_str()),
            _ => None,
        })
    }

    #[test]
    fn fps_is_the_large_number() {
        assert_eq!(
            text_of_size(&screen(&sample()), TextSize::Large),
            Some("60")
        );
    }

    #[test]
    fn settings_hint_is_small_text() {
        let screen = screen(&sample());
        assert_eq!(text_of_size(&screen, TextSize::Small), Some("F10 settings"));
    }

    #[test]
    fn frame_generation_is_left_out_when_off() {
        let mut snapshot = sample();
        snapshot
            .readings
            .retain(|r| r.metric != Metric::FrameGeneration);
        assert!(row(&screen(&snapshot), 1).starts_with("     fps"));
    }

    #[test]
    fn graph_scales_frame_times_to_the_slowest() {
        let screen = screen(&sample());
        let heights = screen.primitives.iter().find_map(|p| match p {
            Primitive::Graph { heights, .. } => Some(heights.clone()),
            _ => None,
        });
        assert_eq!(heights, Some(vec![0.5, 1.0, 0.75]));
    }

    #[test]
    fn lines_show_usage_and_vram_split() {
        let theme = Theme::default();
        let screen = screen(&sample());
        let lines = lines(&screen);
        assert_eq!(lines[0], &vec![(0.37, color(theme.cpu))]);
        assert_eq!(lines[1], &vec![(0.98, color(theme.gpu))]);
        assert_eq!(lines[2][0], (0.5, color(theme.vram_game)));
        assert!((lines[2][1].0 - 0.1).abs() < 1e-6);
        assert_eq!(lines[3].len(), 1);
    }

    #[test]
    fn missing_values_show_a_dash_and_draw_no_fill() {
        let mut snapshot = sample();
        snapshot.readings.iter_mut().for_each(|r| {
            r.value = None;
            r.history.clear();
        });
        let screen = screen(&snapshot);
        assert_eq!(
            row(&screen, 6),
            format!("CPU{}{MISSING}{}{MISSING}", " ".repeat(16), " ".repeat(9))
        );
        assert!(lines(&screen).iter().all(|segments| segments.is_empty()));
        assert!(
            screen
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::Graph { heights, .. } if heights.is_empty()))
        );
    }

    /// The default layout without the lows and the GPU's usage and
    /// temperature, and with the frame time as text only.
    fn sparse_layout() -> Layout {
        let mut layout = Layout::default();
        for block in &mut layout.blocks {
            let gpu = block.component.is_some_and(|c| c.kind == Kind::Gpu);
            for item in &mut block.items {
                let low = matches!(item.metric, Metric::Low1 | Metric::Low01);
                if low || gpu && item.metric != Metric::Memory {
                    item.shown = false;
                }
                if item.metric == Metric::FrameTime {
                    item.graph = Graph::None;
                }
            }
        }
        layout
    }

    #[test]
    fn hidden_and_unreadable_items_leave_no_gap() {
        let layout = sparse_layout();
        let mut snapshot = sample();
        let cpu_temperature = snapshot
            .readings
            .iter_mut()
            .find(|r| r.component.kind == Kind::Cpu && r.metric == Metric::Temperature);
        cpu_temperature.unwrap().support = Support::NeedsPawnIo;
        let screen = screen_of(&snapshot, &layout);
        assert_eq!(screen.buffer.area.height, 6);
        assert_eq!(row(&screen, 2), format!("CPU{}37%", " ".repeat(14)));
        assert!(row(&screen, 3).starts_with("VRAM"));
        assert!(row(&screen, 4).starts_with("RAM"));
        assert!(
            !screen
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::Graph { .. }))
        );
        let hint_row = screen.primitives.iter().find_map(|p| match p {
            Primitive::Text {
                area,
                size: TextSize::Small,
                ..
            } => Some(area.y),
            _ => None,
        });
        assert_eq!(hint_row, Some(5));
    }

    #[test]
    fn frame_latency_rows_have_labels_units_and_a_dash_when_missing() {
        let mut layout = Layout::default();
        for item in &mut layout.blocks[0].items {
            item.shown = true;
        }
        let mut snapshot = sample();
        snapshot.readings.extend([
            number(Kind::Frames, Metric::DisplayLatency, 31.26),
            reading(Kind::Frames, Metric::ClickLatency, None),
            number(Kind::Frames, Metric::PcLatency, 24.0),
            number(Kind::Frames, Metric::GpuBusy, 8.04),
            reading(
                Kind::Frames,
                Metric::PresentMode,
                Some(Value::Text("Composed: Flip".into())),
            ),
            number(Kind::Frames, Metric::DroppedFrames, 3.0),
        ]);
        let screen = screen_of(&snapshot, &layout);
        let rows: Vec<String> = (6..12).map(|y| row(&screen, y)).collect();
        assert_eq!(
            rows,
            [
                format!("latency{}31.3 ms", " ".repeat(16)),
                format!("click{}—", " ".repeat(24)),
                format!("PC latency{}24.0 ms", " ".repeat(13)),
                format!("GPU busy{}8.0 ms", " ".repeat(16)),
                format!("mode{}Composed: Flip", " ".repeat(12)),
                format!("dropped{}3", " ".repeat(22)),
            ]
        );
    }

    #[test]
    fn a_long_name_takes_its_own_row_and_a_color_overrides_the_theme() {
        let mut layout = Layout::default();
        let cpu = &mut layout.blocks[1];
        cpu.title = Title::Name;
        cpu.items[1].color = Some(Rgb(1, 2, 3));
        let gpu = &mut layout.blocks[2];
        gpu.title = Title::Custom;
        gpu.custom_title = "Main graphics card".into();
        let screen = screen_of(&sample(), &layout);
        assert_eq!(row(&screen, 6), "AMD Ryzen 7 9800X3D");
        // The short name keeps the row's label, so its values line up with
        // the other blocks' rows (user ruling, 2026-12-14).
        let values = format!("CPU{}37%{}62 °C", " ".repeat(14), " ".repeat(5));
        assert_eq!(row(&screen, 7), values);
        assert_eq!(screen.buffer[(WIDTH - 1, 7)].fg, Color::Rgb(1, 2, 3));
        assert_eq!(row(&screen, 8), "Main graphics card");
        assert!(row(&screen, 9).starts_with("GPU     "));
    }

    #[test]
    fn a_label_gives_the_item_its_own_row_and_a_custom_title_replaces_the_short_one() {
        let mut layout = Layout::default();
        layout.blocks[0].items[3].label = Some("P1".into());
        layout.blocks[1].items[1].label = Some("Temp".into());
        layout.blocks[2].title = Title::Custom;
        layout.blocks[2].custom_title = "GPU1".into();
        let screen = screen_of(&sample(), &layout);
        assert!(row(&screen, 4).starts_with("P1  "));
        assert_eq!(row(&screen, 6), format!("CPU{}37%", " ".repeat(14)));
        assert_eq!(row(&screen, 7), format!("Temp{}62 °C", " ".repeat(11)));
        assert!(row(&screen, 8).starts_with("GPU1 "));
    }

    #[test]
    fn a_usage_fill_is_a_bar_behind_its_row_instead_of_the_line() {
        let theme = Theme::default();
        let mut layout = Layout::default();
        layout.blocks[1].items[0].graph = Graph::UsageFill;
        let screen = screen_of(&sample(), &layout);
        let fills: Vec<(Rect, &Vec<(f32, Color)>)> = screen
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Fill { area, segments } => Some((*area, segments)),
                _ => None,
            })
            .collect();
        let cpu = color(theme.cpu);
        assert_eq!(fills, [(Rect::new(0, 6, WIDTH, 1), &vec![(0.37, cpu)])]);
        assert_eq!(lines(&screen)[0], &vec![(0.98, color(theme.gpu))]);
    }

    #[test]
    fn a_line_graph_follows_its_row_in_the_block_color() {
        let theme = Theme::default();
        let mut snapshot = sample();
        snapshot.readings[6].history = vec![31.0, 62.0];
        let mut layout = Layout::default();
        layout.blocks[0].items[2].graph = Graph::Line;
        layout.blocks[1].items[1].graph = Graph::Line;
        let screen = screen_of(&snapshot, &layout);
        let graphs: Vec<(u16, &Vec<f32>, Color, GraphStyle)> = screen
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Graph {
                    area,
                    heights,
                    color,
                    style,
                } => Some((area.y, heights, *color, *style)),
                _ => None,
            })
            .collect();
        assert_eq!(graphs[0].3, GraphStyle::Line);
        assert_eq!(
            graphs[1],
            (7, &vec![0.5, 1.0], color(theme.cpu), GraphStyle::Line)
        );
        assert!(row(&screen, 9).starts_with("GPU"));
    }

    #[test]
    fn usage_graphs_are_on_a_scale_of_100_percent() {
        let mut snapshot = sample();
        snapshot.readings[5].history = vec![25.0, 50.0];
        snapshot.readings[6].history = vec![31.0, 62.0];
        let mut layout = Layout::default();
        layout.blocks[1].items[0].graph = Graph::Bars;
        layout.blocks[1].items[1].graph = Graph::Bars;
        let screen = screen_of(&snapshot, &layout);
        let heights: Vec<&Vec<f32>> = screen
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Graph { heights, .. } => Some(heights),
                _ => None,
            })
            .collect();
        assert_eq!(heights[1..], [&vec![0.25, 0.5], &vec![0.5, 1.0]]);
    }

    #[test]
    fn generated_frames_draw_a_second_graph_on_the_same_scale() {
        let theme = Theme::default();
        let mut snapshot = sample();
        snapshot.readings[1].history = vec![5.0, 10.0];
        let screen = screen(&snapshot);
        let graphs: Vec<(Rect, &Vec<f32>, Color)> = screen
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Graph {
                    area,
                    heights,
                    color,
                    ..
                } => Some((*area, heights, *color)),
                _ => None,
            })
            .collect();
        assert_eq!(graphs[0].1, &vec![0.5, 1.0, 0.75]);
        assert_eq!(graphs[1].0, graphs[0].0);
        assert_eq!(graphs[1].1, &vec![0.25, 0.5]);
        assert_eq!(graphs[1].2, color(theme.frame_generation));
    }

    /// Eleven threads, so two-digit numbers show up.
    const THREADS: [f32; 11] = [
        37.0, 12.0, 80.0, 5.0, 100.0, 9.0, 0.0, 50.0, 25.0, 64.0, 7.0,
    ];

    /// The sample with `THREADS`, shown in `graph`'s form.
    fn threads_screen(graph: Graph) -> Screen {
        let mut snapshot = sample();
        let values = THREADS.to_vec();
        let threads = reading(Kind::Cpu, Metric::ThreadUsage, Some(Value::List(values)));
        snapshot.readings.push(threads);
        let mut layout = Layout::default();
        let item = &mut layout.blocks[1].items[2];
        (item.shown, item.graph) = (true, graph);
        screen_of(&snapshot, &layout)
    }

    fn graph_areas(screen: &Screen) -> Vec<(Rect, &Vec<f32>, GraphStyle)> {
        let graphs = screen.primitives.iter().filter_map(|p| match p {
            Primitive::Graph {
                area,
                heights,
                style,
                ..
            } => Some((*area, heights, *style)),
            _ => None,
        });
        graphs.collect()
    }

    fn fills(screen: &Screen) -> Vec<(Rect, Vec<(f32, Color)>)> {
        let fills = screen.primitives.iter().filter_map(|p| match p {
            Primitive::Fill { area, segments } => Some((*area, segments.clone())),
            _ => None,
        });
        fills.collect()
    }

    fn assert_thread_text(screen: &Screen) {
        assert_eq!(row(screen, 7), "  0    37%  1    12%  2    80%");
        assert_eq!(row(screen, 8), "  3     5%  4   100%  5     9%");
        assert_eq!(row(screen, 9), "  6     0%  7    50%  8    25%");
        assert_eq!(row(screen, 10), "  9    64% 10     7%");
        assert!(row(screen, 11).starts_with("GPU"));
    }

    #[test]
    fn threads_as_text_fill_three_per_row_under_the_cpu() {
        let screen = threads_screen(Graph::None);
        assert_thread_text(&screen);
        assert_eq!(fills(&screen), []);
    }

    #[test]
    fn threads_as_bars_are_usage_fractions_in_columns() {
        let fractions: Vec<f32> = THREADS.iter().map(|value| value / 100.0).collect();
        let columns = threads_screen(Graph::Bars);
        let area = Rect::new(0, 7, WIDTH, GRAPH_ROWS);
        assert_eq!(
            graph_areas(&columns)[1],
            (area, &fractions, GraphStyle::Columns)
        );
        assert!(row(&columns, 9).starts_with("GPU"));
    }

    #[test]
    fn stacked_threads_are_the_text_with_a_usage_fill_behind_each_cell() {
        let screen = threads_screen(Graph::StackedBars);
        assert_thread_text(&screen);
        let cpu = color(Theme::default().cpu);
        let fills = fills(&screen);
        assert_eq!(fills.len(), THREADS.len());
        assert_eq!(fills[0], (Rect::new(1, 7, 9, 1), vec![(0.37, cpu)]));
        assert_eq!(fills[4], (Rect::new(11, 8, 9, 1), vec![(1.0, cpu)]));
        assert_eq!(fills[10], (Rect::new(11, 10, 9, 1), vec![(0.07, cpu)]));
    }

    #[test]
    fn several_gpus_are_numbered_blocks_with_their_own_names() {
        assert!(row(&screen(&sample()), 7).starts_with("GPU "));
        let mut snapshot = sample();
        let second = Component {
            kind: Kind::Gpu,
            index: 1,
        };
        for (metric, value) in [(Metric::Usage, 12.0), (Metric::Temperature, 45.0)] {
            let reading = Reading {
                component: second,
                ..number(Kind::Gpu, metric, value)
            };
            snapshot.readings.push(reading);
        }
        snapshot.names.push((second, "Radeon RX 7600".into()));
        let mut layout = Layout::default();
        layout.add_detected(&snapshot.components());
        let screen = screen_of(&snapshot, &layout);
        assert!(row(&screen, 7).starts_with("GPU1 "));
        assert!(row(&screen, 9).starts_with("GPU2 "));
        assert!(row(&screen, 10).starts_with("RAM"));
        layout.blocks[3].title = Title::Name;
        let named = screen_of(&snapshot, &layout);
        assert_eq!(row(&named, 9), "Radeon RX 7600");
        assert!(row(&named, 7).starts_with("GPU1 "));
    }

    fn with_program_info() -> Snapshot {
        let text =
            |kind, metric, value: &str| reading(kind, metric, Some(Value::Text(value.to_string())));
        let mut snapshot = sample();
        let program = component(Kind::Program);
        snapshot.names.push((program, "Cyberpunk 2077".into()));
        snapshot.readings.extend([
            text(Kind::Program, Metric::Executable, "Cyberpunk2077.exe"),
            text(Kind::Program, Metric::FileVersion, "2.21.0.0"),
            text(Kind::Program, Metric::GraphicsApi, "D3D12"),
            text(Kind::Spectrack, Metric::FileVersion, "2026.3.1"),
        ]);
        snapshot
    }

    #[test]
    fn program_info_starts_hidden() {
        let hidden = screen(&with_program_info());
        let height = hidden.buffer.area.height;
        assert!((0..height).all(|y| !row(&hidden, y).contains("Program")));
    }

    #[test]
    fn program_info_shows_its_name_then_labeled_text_rows() {
        let snapshot = with_program_info();
        let mut layout = Layout::default();
        for block in &mut layout.blocks[8..] {
            block.items.iter_mut().for_each(|item| item.shown = true);
        }
        let shown = screen_of(&snapshot, &layout);
        assert_eq!(row(&shown, 10), "Program");
        let rows = [
            ("exe", "Cyberpunk2077.exe"),
            ("version", "2.21.0.0"),
            ("API", "D3D12"),
            ("Spectrack", "2026.3.1"),
        ];
        for (y, (label, value)) in (11..).zip(rows) {
            let text = row(&shown, y);
            assert!(text.starts_with(&format!("{label} ")), "{text}");
            assert!(text.ends_with(&format!(" {value}")), "{text}");
        }
        layout.blocks[10].title = Title::Name;
        assert_eq!(row(&screen_of(&snapshot, &layout), 10), "Cyberpunk 2077");
    }

    #[test]
    fn a_normal_size_fps_stays_on_one_row_of_regular_text() {
        let mut layout = Layout::default();
        layout.blocks[0].items[0].size = Size::Normal;
        let screen = screen_of(&sample(), &layout);
        assert_eq!(text_of_size(&screen, TextSize::Large), None);
        assert!(row(&screen, 0).starts_with("60 (119) fps"));
        assert!(row(&screen, 0).ends_with("16.8 ms"));
    }

    #[test]
    fn windows_counters_show_their_units_and_tenths_of_a_percent() {
        let mut layout = Layout::default();
        layout
            .blocks
            .retain(|b| b.component == Some(component(Kind::Windows)));
        layout.blocks[0]
            .items
            .iter_mut()
            .for_each(|i| i.shown = true);
        let snapshot = Snapshot {
            names: Vec::new(),
            readings: vec![
                number(Kind::Windows, Metric::ContextSwitches, 52_000.0),
                number(Kind::Windows, Metric::ProcessorQueue, 3.0),
                number(Kind::Windows, Metric::DpcTime, 1.26),
                number(Kind::Windows, Metric::InterruptTime, 0.04),
                number(Kind::Windows, Metric::PagingRate, 12.0),
                number(Kind::Windows, Metric::StandbyMemory, 3.46),
            ],
        };
        let screen = screen_of(&snapshot, &layout);
        let text: Vec<String> = (0..screen.buffer.area.height)
            .map(|y| row(&screen, y))
            .collect();
        for wanted in [
            "switches", "52000/s", "queue", " 3", "DPC time", "1.3%", "IRQ time", "0.0%", "paging",
            "12/s", "standby", "3.5 GB",
        ] {
            assert!(
                text.iter().any(|row| row.contains(wanted)),
                "{wanted} in {text:?}"
            );
        }
    }

    #[test]
    fn a_bridged_sensor_shows_its_source_s_label_and_text() {
        let bridged = Component {
            kind: Kind::Bridge,
            index: 0,
        };
        let layout = Layout {
            blocks: vec![Block {
                component: None,
                title: Title::Custom,
                custom_title: "HWiNFO".into(),
                items: vec![Item {
                    label: Some("Tctl".into()),
                    ..Item::new(bridged, Metric::Bridge, Graph::None)
                }],
            }],
            detected: Vec::new(),
            bridge: Vec::new(),
        };
        let snapshot = Snapshot {
            names: Vec::new(),
            readings: vec![Reading {
                component: bridged,
                ..reading(
                    Kind::Bridge,
                    Metric::Bridge,
                    Some(Value::Text("61.3 °C".into())),
                )
            }],
        };
        let screen = screen_of(&snapshot, &layout);
        assert_eq!(row(&screen, 0), "HWiNFO");
        let shown = row(&screen, 1);
        assert!(
            shown.starts_with("Tctl ") && shown.ends_with(" 61.3 °C"),
            "{shown}"
        );
    }
}
