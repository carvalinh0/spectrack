//! The in-game overlay, laid out after `infos.png`: a large FPS number, the
//! frame-time graph, then one row per metric with a thin line under the
//! usage rows.

use crate::Screen;
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Style};
use spectrack_core::format::{self, MISSING};
use spectrack_core::i18n::Texts;
use spectrack_core::settings::Sections;
use spectrack_core::stats::Stats;
use spectrack_core::theme::{Rgb, Theme};
use spectrack_render::{LARGE_SCALE, Primitive, TextSize};

/// Wide enough for the longest row, `VRAM  14.2 / 31.9 GB`, with room between
/// label and values as in `infos.png`.
const WIDTH: u16 = 30;
/// Right edge of the middle column (fps of the lows, usage percent).
const MIDDLE_END: u16 = 20;
const GRAPH_ROWS: u16 = 2;

pub fn overlay(
    stats: &Stats,
    sections: &Sections,
    theme: &Theme,
    texts: &Texts,
    settings_key: &str,
) -> Screen {
    let mut buffer = Buffer::empty(Rect::new(0, 0, WIDTH, height(sections)));
    let mut primitives = vec![header(&mut buffer, stats, theme, texts)];
    let mut y = 2;
    if sections.graph {
        primitives.push(Primitive::Graph {
            area: Rect::new(0, y, WIDTH, GRAPH_ROWS),
            heights: graph_heights(&stats.frame_times_ms),
            color: color(theme.graph),
        });
        y += GRAPH_ROWS;
    }
    if sections.lows {
        let fps_unit = format!(" {}", texts.get("overlay.fps"));
        let low_1 = texts.get("overlay.low_1");
        low_row(&mut buffer, y, low_1, stats.low_1_fps, &fps_unit, theme);
        let low_01 = texts.get("overlay.low_01");
        low_row(
            &mut buffer,
            y + 1,
            low_01,
            stats.low_01_fps,
            &fps_unit,
            theme,
        );
        y += 2;
    }
    if sections.cpu {
        let cpu = (stats.cpu_usage_pct, stats.cpu_temp_c);
        let label = texts.get("overlay.cpu");
        primitives.push(usage_row(&mut buffer, y, label, cpu, theme.cpu, theme));
        y += 1;
    }
    if sections.gpu {
        let gpu = (stats.gpu_usage_pct, stats.gpu_temp_c);
        let label = texts.get("overlay.gpu");
        primitives.push(usage_row(&mut buffer, y, label, gpu, theme.gpu, theme));
        y += 1;
    }
    if sections.ram {
        let ram = (stats.ram_used_gb, stats.ram_total_gb);
        memory_row(&mut buffer, y, texts.get("overlay.ram"), ram, theme);
        let fill = format::fraction(stats.ram_used_gb, stats.ram_total_gb);
        let segments = fill
            .map(|f| vec![(f, color(theme.ram))])
            .unwrap_or_default();
        primitives.push(line_under(y, segments, theme));
        y += 1;
    }
    if sections.vram {
        let vram = (stats.vram_used_gb, stats.vram_total_gb);
        memory_row(&mut buffer, y, texts.get("overlay.vram"), vram, theme);
        primitives.push(line_under(y, vram_segments(stats, theme), theme));
        y += 1;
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

/// The FPS header, the rows of each shown section and the settings hint.
fn height(sections: &Sections) -> u16 {
    let rows = [
        (sections.graph, GRAPH_ROWS),
        (sections.lows, 2),
        (sections.cpu, 1),
        (sections.gpu, 1),
        (sections.ram, 1),
        (sections.vram, 1),
    ];
    let shown: u16 = rows.iter().filter(|(on, _)| *on).map(|(_, n)| n).sum();
    2 + shown + 1
}

/// The large FPS number, then frame generation's fps in parentheses as in
/// `infos.png`, the unit and the frame time.
fn header(buffer: &mut Buffer, stats: &Stats, theme: &Theme, texts: &Texts) -> Primitive {
    let fps = format::whole(stats.fps);
    let large_width = width(&fps) * LARGE_SCALE as u16;
    let mut x = large_width + 1;
    if let Some(generated) = stats.frame_generation_fps {
        let generated = format!("({})", format::whole(Some(generated)));
        put(buffer, x, 1, &generated, theme.frame_generation);
        x += width(&generated) + 1;
    }
    put(buffer, x, 1, texts.get("overlay.fps"), theme.text);
    let frame_time = with_unit(format::one_decimal(stats.frame_time_ms), " ms");
    put_right(buffer, WIDTH, 1, &frame_time, theme.value);
    Primitive::Text {
        area: Rect::new(0, 0, large_width, 2),
        text: fps,
        color: color(theme.strong),
        size: TextSize::Large,
    }
}

fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

/// Every character the overlay uses is one cell wide.
fn width(text: &str) -> u16 {
    text.chars().count() as u16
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

fn put_right(buffer: &mut Buffer, end: u16, y: u16, text: &str, rgb: Rgb) {
    put(buffer, end.saturating_sub(width(text)), y, text, rgb);
}

/// Each frame time as a fraction of the slowest, so spikes reach the top.
fn graph_heights(frame_times_ms: &[f32]) -> Vec<f32> {
    let slowest = frame_times_ms.iter().copied().fold(0.0, f32::max);
    if slowest <= 0.0 {
        return Vec::new();
    }
    frame_times_ms.iter().map(|t| t / slowest).collect()
}

fn low_row(
    buffer: &mut Buffer,
    y: u16,
    label: &str,
    fps: Option<f32>,
    fps_unit: &str,
    theme: &Theme,
) {
    put(buffer, 0, y, label, theme.text);
    put_right(
        buffer,
        MIDDLE_END,
        y,
        &with_unit(format::whole(fps), fps_unit),
        theme.value,
    );
    let frame_time = format::frame_time_of_fps(fps);
    put_right(
        buffer,
        WIDTH,
        y,
        &with_unit(format::one_decimal(frame_time), " ms"),
        theme.value,
    );
}

fn usage_row(
    buffer: &mut Buffer,
    y: u16,
    label: &str,
    (usage, temperature): (Option<f32>, Option<f32>),
    accent: Rgb,
    theme: &Theme,
) -> Primitive {
    put(buffer, 0, y, label, theme.text);
    put_right(
        buffer,
        MIDDLE_END,
        y,
        &with_unit(format::whole(usage), "%"),
        theme.value,
    );
    put_right(
        buffer,
        WIDTH,
        y,
        &with_unit(format::whole(temperature), " °C"),
        theme.value,
    );
    let fill = format::fraction(usage, Some(100.0));
    line_under(
        y,
        fill.map(|f| vec![(f, color(accent))]).unwrap_or_default(),
        theme,
    )
}

fn memory_row(
    buffer: &mut Buffer,
    y: u16,
    label: &str,
    (used, total): (Option<f32>, Option<f32>),
    theme: &Theme,
) {
    put(buffer, 0, y, label, theme.text);
    put_right(
        buffer,
        WIDTH,
        y,
        &format!("{} GB", format::pair(used, total)),
        theme.value,
    );
}

/// The game's share first, then other processes, as the colored segments of
/// the VRAM line in `infos.png`.
fn vram_segments(stats: &Stats, theme: &Theme) -> Vec<(f32, Color)> {
    let others = stats
        .vram_used_gb
        .zip(stats.vram_game_gb)
        .map(|(used, game)| used - game);
    let game = format::fraction(stats.vram_game_gb, stats.vram_total_gb);
    let others = format::fraction(others, stats.vram_total_gb);
    [(game, theme.vram_game), (others, theme.vram_other)]
        .into_iter()
        .filter_map(|(fraction, rgb)| Some((fraction?, color(rgb))))
        .collect()
}

fn line_under(y: u16, segments: Vec<(f32, Color)>, theme: &Theme) -> Primitive {
    Primitive::Line {
        area: Rect::new(0, y, WIDTH, 1),
        segments,
        track: color(theme.track),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectrack_core::i18n::Language;
    use spectrack_core::settings::Settings;

    fn sample() -> Stats {
        Stats {
            fps: Some(59.6),
            frame_generation_fps: Some(119.4),
            frame_time_ms: Some(16.78),
            low_1_fps: Some(48.0),
            low_01_fps: Some(41.0),
            cpu_usage_pct: Some(37.0),
            cpu_temp_c: Some(62.0),
            gpu_usage_pct: Some(98.0),
            gpu_temp_c: Some(71.0),
            ram_used_gb: Some(14.2),
            ram_total_gb: Some(31.9),
            vram_game_gb: Some(6.0),
            vram_used_gb: Some(7.2),
            vram_total_gb: Some(12.0),
            frame_times_ms: vec![10.0, 20.0, 15.0],
        }
    }

    fn screen(stats: &Stats) -> Screen {
        let texts = Texts::load(Language::PtBr);
        overlay(
            stats,
            &Settings::default().sections,
            &Theme::default(),
            &texts,
            "F10",
        )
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
        assert!(row(&screen, 5).starts_with("0,1% low"));
        assert_eq!(
            row(&screen, 6),
            format!("CPU{}37%{}62 °C", " ".repeat(14), " ".repeat(5))
        );
        assert!(row(&screen, 7).starts_with("GPU"));
        assert_eq!(
            row(&screen, 8),
            format!("RAM{}14.2 / 31.9 GB", " ".repeat(13))
        );
        assert!(row(&screen, 9).starts_with("VRAM"));
        assert_eq!(row(&screen, 10), "");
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
        assert_eq!(text_of_size(&screen, TextSize::Small), Some("F10 config"));
    }

    #[test]
    fn frame_generation_is_left_out_when_off() {
        let stats = Stats {
            frame_generation_fps: None,
            ..sample()
        };
        assert!(row(&screen(&stats), 1).starts_with("     fps"));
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
        let color = |rgb: Rgb| Color::Rgb(rgb.0, rgb.1, rgb.2);
        let screen = screen(&sample());
        let lines = lines(&screen);
        assert_eq!(lines[0], &vec![(0.37, color(theme.cpu))]);
        assert_eq!(lines[1], &vec![(0.98, color(theme.gpu))]);
        assert_eq!(lines[3][0], (0.5, color(theme.vram_game)));
        assert!((lines[3][1].0 - 0.1).abs() < 1e-6);
    }

    #[test]
    fn missing_values_show_a_dash_and_draw_no_fill() {
        let screen = screen(&Stats::default());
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

    #[test]
    fn hidden_sections_leave_no_gap() {
        let mut sections = Settings::default().sections;
        sections.graph = false;
        sections.lows = false;
        sections.gpu = false;
        let texts = Texts::load(Language::PtBr);
        let screen = overlay(&sample(), &sections, &Theme::default(), &texts, "F10");
        assert_eq!(screen.buffer.area.height, 6);
        assert!(row(&screen, 2).starts_with("CPU"));
        assert!(row(&screen, 3).starts_with("RAM"));
        assert!(row(&screen, 4).starts_with("VRAM"));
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
}
