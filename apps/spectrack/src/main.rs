//! The executable. Data flows: sensors and frame times (`platform`, `hook`)
//! → `core` → `ui` grid → `render` → overlay window, or the DLL through `ipc`.
//!
//! For now it shows the overlay with fixed data, the visual proof of step 2a.

use spectrack_core::i18n::{Language, Texts};
use spectrack_core::stats::Stats;
use spectrack_core::theme::Theme;
use spectrack_render::Fonts;

/// Bars that fit the overlay's graph: 330 px at 3 px per bar.
const SAMPLE_FRAMES: usize = 110;

fn main() -> std::io::Result<()> {
    let theme = Theme::default();
    let texts = Texts::load(Language::PtBr);
    let screen = spectrack_ui::overlay(&sample_stats(), &theme, &texts, "F10");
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

/// Plausible fixed numbers for a 60 fps game, with a hitch every 37 frames
/// so the graph shows spikes as in `infos.png`.
fn sample_stats() -> Stats {
    let frame_times_ms = (0..SAMPLE_FRAMES)
        .map(|i| {
            if i % 37 == 36 {
                31.0
            } else {
                15.2 + (i * 7 % 5) as f32 * 0.8
            }
        })
        .collect();
    Stats {
        fps: Some(60.0),
        frame_generation_fps: Some(120.0),
        frame_time_ms: Some(16.7),
        low_1_fps: Some(48.0),
        low_01_fps: Some(32.0),
        cpu_usage_pct: Some(37.0),
        cpu_temp_c: Some(62.0),
        gpu_usage_pct: Some(98.0),
        gpu_temp_c: Some(71.0),
        ram_used_gb: Some(14.2),
        ram_total_gb: Some(31.9),
        vram_game_gb: Some(6.8),
        vram_used_gb: Some(8.1),
        vram_total_gb: Some(12.0),
        frame_times_ms,
    }
}
