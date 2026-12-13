//! The executable. Data flows: sensors and frame times (`platform`)
//! → `core` → `ui` grid → `render` → overlay window.
//!
//! For now the overlay shows sample data: fixed sensor values, and FPS and
//! lows computed by `core` from sample frame times. F10 opens the settings
//! menu. Until the tray icon (step 5), closing the console ends the program.

use spectrack_core::frames::{FrameWindow, Lows};
use spectrack_core::i18n::{Language, Texts};
use spectrack_core::reading::{Component, Kind, Metric, Reading, Snapshot, Support, Value};
use spectrack_core::settings::Settings;
use spectrack_core::theme::Theme;
use spectrack_platform::{App, Event, Frame, Image, Key};
use spectrack_render::{Fonts, Opacity};
use spectrack_ui::{Action, Input, Menu, Screen};

/// Bars that fit the overlay's graph: 330 px at 3 px per bar.
const GRAPH_FRAMES: usize = 110;

/// About 31 s at 60 fps, a little more than the lows' window.
const SAMPLE_FRAMES: usize = 1900;

/// Virtual-key code of F10, the default menu key, and its name on screen.
const MENU_KEY: u16 = 0x79;
const MENU_KEY_NAME: &str = "F10";

/// The menu is read closely, and `configurações.png` is opaque.
const MENU_ALPHA: u8 = 255;

fn main() -> std::io::Result<()> {
    let frames = sample_frames();
    let mut settings = Settings::default();
    let snapshot = sample_snapshot(&frames, settings.lows);
    settings.layout.add_detected(&snapshot.components());
    let mut app = Spectrack {
        settings,
        menu: None,
        theme: Theme::default(),
        fonts: Fonts::embedded(),
        frames,
        snapshot,
        system_language: Language::from_locale_name(&spectrack_platform::user_language()),
    };
    spectrack_platform::run(&mut app, MENU_KEY)
}

struct Spectrack {
    settings: Settings,
    /// `None` while the menu is closed.
    menu: Option<Menu>,
    theme: Theme,
    fonts: Fonts,
    frames: FrameWindow,
    /// Rebuilt each frame from `frames`, so the lows follow the setting.
    snapshot: Snapshot,
    /// Used while the language setting is automatic.
    system_language: Language,
}

impl App for Spectrack {
    fn frame(&mut self) -> Frame {
        self.snapshot = sample_snapshot(&self.frames, self.settings.lows);
        let texts = self.texts();
        let (settings, theme) = (&self.settings, &self.theme);
        let overlay = spectrack_ui::overlay(
            &self.snapshot,
            &settings.layout,
            theme,
            &texts,
            MENU_KEY_NAME,
        );
        let menu = self
            .menu
            .as_ref()
            .map(|menu| menu.screen(settings, &self.snapshot, theme, &texts, MENU_KEY_NAME));
        Frame {
            overlay: self.image(
                &overlay,
                settings.window_alpha(theme),
                Opacity {
                    text: settings.text_alpha(),
                    graphs: settings.graph_alpha(),
                },
            ),
            menu: menu.map(|menu| self.image(&menu, MENU_ALPHA, Opacity::FULL)),
        }
    }

    fn handle(&mut self, event: Event) -> bool {
        let input = match event {
            Event::MenuKey => {
                self.menu = match self.menu {
                    Some(_) => None,
                    None => Some(Menu::default()),
                };
                return true;
            }
            Event::Key(key) => input_of(key),
            Event::Char(ch) if self.fonts.can_draw(ch) => Input::Char(ch),
            Event::Char(_) => return false,
            Event::Click { x, y } => {
                let (column, row) = self.cell_at(x, y);
                Input::Click { column, row }
            }
            Event::Hover { x, y } => {
                let (column, row) = self.cell_at(x, y);
                Input::Hover { column, row }
            }
            Event::Wheel { notches, x, y } => {
                let (column, row) = self.cell_at(x, y);
                Input::Wheel {
                    notches,
                    column,
                    row,
                }
            }
        };
        let texts = self.texts();
        let Some(menu) = &mut self.menu else {
            return false;
        };
        // Only a pointer move is compared: it is the one that comes in floods.
        let before = matches!(input, Input::Hover { .. }).then(|| menu.clone());
        if menu.handle(input, &mut self.settings, &self.snapshot, &texts) == Action::Close {
            self.menu = None;
            return true;
        }
        before.is_none_or(|before| before != *menu)
    }
}

impl Spectrack {
    fn texts(&self) -> Texts {
        Texts::load(self.settings.language.unwrap_or(self.system_language))
    }

    /// The menu cell under a point in the menu's pixels.
    fn cell_at(&self, x: u32, y: u32) -> (u16, u16) {
        (
            (x / self.fonts.cell_width()) as u16,
            (y / self.fonts.cell_height()) as u16,
        )
    }

    fn image(&self, screen: &Screen, alpha: u8, opacity: Opacity) -> Image {
        let background = self.theme.background;
        let background = [background.0, background.1, background.2, alpha];
        let canvas = spectrack_render::draw(
            &screen.buffer,
            &screen.primitives,
            &self.fonts,
            background,
            opacity,
        );
        Image {
            pixels: canvas.pixels,
            width: canvas.width,
            height: canvas.height,
        }
    }
}

fn input_of(key: Key) -> Input {
    match key {
        Key::Up => Input::Up,
        Key::Down => Input::Down,
        Key::Left => Input::Left,
        Key::Right => Input::Right,
        Key::Enter => Input::Enter,
        Key::Escape => Input::Escape,
        Key::ShiftUp => Input::MoveUp,
        Key::ShiftDown => Input::MoveDown,
        Key::Backspace => Input::Backspace,
    }
}

/// Frame times of a plausible 60 fps game, with a hitch every 37 frames so
/// the graph shows spikes as in `infos.png`.
fn sample_frames() -> FrameWindow {
    let mut frames = FrameWindow::default();
    for i in 0..SAMPLE_FRAMES {
        frames.push(if i % 37 == 36 {
            31.0
        } else {
            15.2 + (i * 7 % 5) as f32 * 0.8
        });
    }
    frames
}

/// Fixed sensors, and FPS and lows from `frames`.
fn sample_snapshot(frames: &FrameWindow, lows: Lows) -> Snapshot {
    let summary = frames.summary(lows);
    let reading = |kind: Kind, metric: Metric, value: Option<Value>| Reading {
        component: Component::first(kind),
        metric,
        support: Support::Yes,
        value,
        history: Vec::new(),
    };
    let number = |kind: Kind, metric: Metric, value: Option<f32>| {
        reading(kind, metric, value.map(Value::Number))
    };
    let memory = |kind: Kind, used: f32, total: f32, part: Option<f32>| {
        reading(
            kind,
            Metric::Memory,
            Some(Value::Ratio { used, total, part }),
        )
    };
    let frame_time = Reading {
        history: frames.latest(GRAPH_FRAMES),
        ..number(Kind::Frames, Metric::FrameTime, summary.frame_time_ms)
    };
    let text = |kind: Kind, metric: Metric, text: &str| {
        reading(kind, metric, Some(Value::Text(text.to_string())))
    };
    Snapshot {
        names: vec![
            (Component::first(Kind::Cpu), "AMD Ryzen 7 9800X3D".into()),
            (Component::first(Kind::Gpu), "GeForce RTX 4070 SUPER".into()),
            (Component::first(Kind::Program), "Cyberpunk 2077".into()),
        ],
        readings: vec![
            number(Kind::Frames, Metric::Fps, summary.fps),
            number(
                Kind::Frames,
                Metric::FrameGeneration,
                summary.fps.map(|fps| fps * 2.0),
            ),
            frame_time,
            number(Kind::Frames, Metric::Low1, summary.low_1_fps),
            number(Kind::Frames, Metric::Low01, summary.low_01_fps),
            number(Kind::Cpu, Metric::Usage, Some(37.0)),
            number(Kind::Cpu, Metric::Temperature, Some(62.0)),
            reading(
                Kind::Cpu,
                Metric::ThreadUsage,
                Some(Value::List(vec![
                    88.0, 72.0, 64.0, 51.0, 47.0, 40.0, 36.0, 33.0, 29.0, 24.0, 18.0, 15.0, 11.0,
                    8.0, 5.0, 2.0,
                ])),
            ),
            number(Kind::Gpu, Metric::Usage, Some(98.0)),
            number(Kind::Gpu, Metric::Temperature, Some(71.0)),
            memory(Kind::Gpu, 8.1, 12.0, Some(6.8)),
            memory(Kind::Memory, 14.2, 31.9, None),
            text(Kind::Program, Metric::Executable, "Cyberpunk2077.exe"),
            text(Kind::Program, Metric::FileVersion, "2.21.0.0"),
            text(Kind::Program, Metric::GraphicsApi, "D3D12"),
            text(
                Kind::Spectrack,
                Metric::FileVersion,
                env!("CARGO_PKG_VERSION"),
            ),
        ],
    }
}
