//! The executable. Data flows: sensors and frame times (`platform`)
//! → `core` → `ui` grid → `render` → overlay window.
//!
//! For now it shows the overlay with sample data: fixed sensor values, and
//! FPS and lows computed by `core` from sample frame times.

use spectrack_core::frames::FrameWindow;
use spectrack_core::i18n::Texts;
use spectrack_core::settings::Settings;
use spectrack_core::stats::Stats;
use spectrack_core::theme::Theme;
use spectrack_render::Fonts;

/// Bars that fit the overlay's graph: 330 px at 3 px per bar.
const GRAPH_FRAMES: usize = 110;

/// About 31 s at 60 fps, a little more than the lows' window.
const SAMPLE_FRAMES: usize = 1900;

fn main() -> std::io::Result<()> {
    let theme = Theme::default();
    let settings = Settings::default();
    let texts = Texts::load(settings.language);
    let screen = spectrack_ui::overlay(&sample_stats(), &settings.sections, &theme, &texts, "F10");
    let background = theme.background;
    let background = [
        background.0,
        background.1,
        background.2,
        theme.background_alpha,
    ];
    let canvas = spectrack_render::draw(
        &screen.buffer,
        &screen.primitives,
        &Fonts::embedded(),
        background,
    );
    spectrack_platform::show_layered_window(
        "Spectrack",
        &canvas.pixels,
        canvas.width,
        canvas.height,
    )
}

/// Plausible numbers for a 60 fps game: fixed sensors, and frame times with a
/// hitch every 37 frames so the graph shows spikes as in `infos.png`.
fn sample_stats() -> Stats {
    let mut frames = FrameWindow::default();
    for i in 0..SAMPLE_FRAMES {
        frames.push(if i % 37 == 36 {
            31.0
        } else {
            15.2 + (i * 7 % 5) as f32 * 0.8
        });
    }
    let summary = frames.summary();
    Stats {
        fps: summary.fps,
        frame_generation_fps: summary.fps.map(|fps| fps * 2.0),
        frame_time_ms: summary.frame_time_ms,
        low_1_fps: summary.low_1_fps,
        low_01_fps: summary.low_01_fps,
        cpu_usage_pct: Some(37.0),
        cpu_temp_c: Some(62.0),
        gpu_usage_pct: Some(98.0),
        gpu_temp_c: Some(71.0),
        ram_used_gb: Some(14.2),
        ram_total_gb: Some(31.9),
        vram_game_gb: Some(6.8),
        vram_used_gb: Some(8.1),
        vram_total_gb: Some(12.0),
        frame_times_ms: frames.latest(GRAPH_FRAMES),
    }
}
