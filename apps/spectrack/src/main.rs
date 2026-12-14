//! The executable. Data flows: sensors and frame times (`platform`)
//! → `core` → `ui` grid → `render` → overlay window.
//!
//! Frames come from PresentMon, for the program whose window has the focus.
//! NVIDIA GPUs come from NVML and Windows' GPU counters, read on their own
//! thread. The CPU and memory come from Windows' counters and, for Zen CPUs,
//! PawnIO's AMDFamily17 module, read on another thread with the disks'
//! temperatures from Windows' storage queries, the game's TCP statistics,
//! a fixed set of Windows' own counters and the sensors HWiNFO or AIDA64
//! share, and the charge of Bluetooth mice and headsets.
//! A kernel trace of our own gives the game's disk, network and page-fault
//! activity and the longest DPC and interrupt. The menu key (F10 by default)
//! opens the settings menu and the hide key (F9 by default) hides the overlay;
//! the settings are saved in `%APPDATA%\Spectrack\config.json`. There is no
//! console: the tray icon opens the menu and ends the program.

#![windows_subsystem = "windows"]

use spectrack_core::battery;
use spectrack_core::board;
use spectrack_core::bridge;
use spectrack_core::capture::{Capture, ProcessSummary};
use spectrack_core::config::Config;
use spectrack_core::cpu::{self, CpuInput};
use spectrack_core::dimm;
use spectrack_core::disk;
use spectrack_core::frames::Lows;
use spectrack_core::gpu::{self, GpuInput};
use spectrack_core::history::Histories;
use spectrack_core::i18n::{Language, Texts};
use spectrack_core::kernel;
use spectrack_core::memory;
use spectrack_core::playback::Playback;
use spectrack_core::presentmon::Columns;
use spectrack_core::reading::{Component, Kind, Metric, Reading, Snapshot, Support, Value};
use spectrack_core::settings::{FontChoice, Settings, Shortcut};
use spectrack_core::smu;
use spectrack_core::tcp;
use spectrack_core::theme::{self, THEME_SIZE_LIMIT, Theme, ThemeFile, ThemeSource};
use spectrack_core::windows;
use spectrack_platform::{
    App, Event, Frame, FramesStatus, GpuReader, Hotkey, Image, KernelReader, Key, PresentMon,
    SystemReader, SystemReport,
};
use spectrack_render::{Fonts, Opacity, overlay_size};
use spectrack_ui::{Action, Input, Menu, Screen};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

/// Frames kept for the overlay's graph, which crops the oldest that do not
/// fit. Terminus fits 110 bars at 100% and 120 at 150% (480 px at 4 px per
/// bar); 160 leaves room for an installed font up to 16 px wide at 3 px per
/// bar, or 21 px at 4.
const GRAPH_FRAMES: usize = 160;

/// VK_F1; F2 to F12 follow it.
const VK_F1: u16 = 0x70;

/// The frame-time graph moves on at about every frame of a 60 Hz screen:
/// Windows' timers do not come faster than its 15.6 ms clock tick, so a
/// shorter interval would draw no more often.
const GRAPH_TICK_MS: u32 = 16;

/// The menu is read closely, and `configurações.png` is opaque.
const MENU_ALPHA: u8 = 255;

fn main() -> std::io::Result<()> {
    match spectrack_platform::relaunch_elevated() {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        // Without the rights nearly nothing can be read (2026-12-14).
        Err(error) => {
            let language = Language::from_locale_name(&spectrack_platform::user_language());
            spectrack_platform::alert(Texts::load(language).get("error.needs_admin"));
            return Err(error);
        }
    }
    // Kept to the end of `main`. When Windows cannot tell, this copy runs.
    let _instance = match spectrack_platform::single_instance() {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => {
            let language = Language::from_locale_name(&spectrack_platform::user_language());
            spectrack_platform::alert(Texts::load(language).get("error.already_running"));
            return Ok(());
        }
        Err(_) => None,
    };
    spectrack_platform::stop_traces_on_panic();
    let mut frames = Frames::start();
    frames.update();
    let gpus = GpuReader::start();
    let system = SystemReader::start();
    let kernel = KernelReader::start();
    let system_language = Language::from_locale_name(&spectrack_platform::user_language());
    let (mut settings, config_path) =
        load_settings(spectrack_platform::config_path(), system_language);
    let snapshot = snapshot(&frames, &gpus, &system, &kernel, settings.lows);
    settings.layout.add_detected(&snapshot.components());
    let embedded = Rc::new(Fonts::embedded());
    let mut app = Spectrack {
        settings,
        menu: None,
        menu_image: None,
        theme: Theme::default(),
        theme_name: None,
        fonts: Rc::clone(&embedded),
        overlay_fonts: embedded,
        overlay_font: (overlay_size(100).0, FontChoice::default()),
        menu_font: (overlay_size(100).0, FontChoice::default()),
        installed_fonts: None,
        frames,
        gpus,
        system,
        kernel,
        snapshot,
        system_language,
        config_path,
        hidden: false,
        histories: Histories::new(GRAPH_FRAMES),
    };
    app.refresh();
    let result = spectrack_platform::run(&mut app);
    app.save();
    if let Err(error) = &result {
        let texts = app.texts();
        let text = texts.get("error.windows_failed");
        spectrack_platform::alert(&text.replace("{error}", &error.to_string()));
    }
    result
}

/// The saved settings, or the defaults before the first save, and the file
/// to save them to. A file that cannot be read is kept aside and the user
/// told, rather than lost at the next save.
fn load_settings(path: Option<PathBuf>, language: Language) -> (Settings, Option<PathBuf>) {
    let Some(path) = path else {
        return (Settings::default(), None);
    };
    let read = spectrack_platform::read_config(&path).map(|text| text.map(|t| Config::parse(&t)));
    match read {
        Ok(None) => (Settings::default(), Some(path)),
        Ok(Some(Ok(config))) => (config.settings, Some(path)),
        Ok(Some(Err(_))) | Err(_) => (Settings::default(), keep_aside(path, language)),
    }
}

/// Copies an unreadable config to `config.json.bak`. When even that fails,
/// as with a file an antivirus or OneDrive holds open, this run saves
/// nothing, so the defaults never replace the user's settings.
fn keep_aside(path: PathBuf, language: Language) -> Option<PathBuf> {
    let texts = Texts::load(language);
    match spectrack_platform::keep_unreadable_config(&path) {
        Ok(()) => {
            spectrack_platform::alert(texts.get("error.config_unreadable"));
            Some(path)
        }
        Err(error) => {
            let text = texts.get("error.config_not_saved");
            spectrack_platform::alert(&text.replace("{error}", &error.to_string()));
            None
        }
    }
}

struct Spectrack {
    settings: Settings,
    /// `None` while the menu is closed.
    menu: Option<Menu>,
    /// The menu's last image, kept while only the frame-time graph moves:
    /// the menu shows no graph, and rebuilding it every 16 ms cost the most
    /// of a graph tick.
    menu_image: Option<Image>,
    theme: Theme,
    /// The imported theme `theme` was read from; `None` for the built-in one.
    theme_name: Option<String>,
    /// The menu's font, at the size of the menu scale; its cells are where
    /// clicks land.
    /// Shared with `overlay_fonts` when both scales are the same, so a font
    /// is read and parsed once.
    fonts: Rc<Fonts>,
    /// The height and font `fonts` was built for.
    menu_font: (u32, FontChoice),
    /// The overlay's font, at the size of the overlay scale.
    overlay_fonts: Rc<Fonts>,
    /// The height and font `overlay_fonts` was built for.
    overlay_font: (u32, FontChoice),
    /// `None` until a font list is first needed.
    installed_fonts: Option<Vec<(String, PathBuf)>>,
    frames: Frames,
    gpus: GpuReader,
    system: SystemReader,
    kernel: KernelReader,
    /// Rebuilt at each update interval and after each change in the menu, so
    /// the text keeps still between intervals while graphs move on.
    snapshot: Snapshot,
    /// Used while the language setting is automatic.
    system_language: Language,
    /// Where the settings are saved; `None` keeps them for this run only.
    config_path: Option<PathBuf>,
    /// Hidden by the hide key; the readers keep running.
    hidden: bool,
    /// Usage, memory and temperature over the last intervals, for graphs.
    histories: Histories,
}

impl App for Spectrack {
    fn frame(&mut self) -> Frame {
        self.load_theme();
        let (height, zoom) = overlay_size(self.settings.overlay_scale);
        let wanted = (height, self.settings.font.clone());
        if wanted != self.overlay_font {
            self.overlay_fonts = self.fonts_for(&wanted);
            self.overlay_font = wanted;
        }
        let (menu_height, menu_zoom) = overlay_size(self.settings.menu_scale);
        let wanted = (menu_height, self.settings.font.clone());
        if wanted != self.menu_font {
            self.fonts = self.fonts_for(&wanted);
            self.menu_font = wanted;
        }
        let texts = self.texts();
        if self.menu.is_none() {
            self.menu_image = None;
        } else if self.menu_image.is_none() {
            self.menu_image = self.menu_image(&texts);
        }
        let settings = &self.settings;
        Frame {
            overlay: (!self.hidden).then(|| self.overlay_image(&texts)),
            overlay_zoom: zoom,
            overlay_position: settings.overlay_position,
            anchor: settings.anchor,
            menu_zoom,
            menu: self.menu_image.clone(),
        }
    }

    fn tick_ms(&self) -> u32 {
        self.settings.update_interval_ms
    }

    fn graph_tick_ms(&self) -> Option<u32> {
        let graph = !self.hidden && self.settings.layout.draws_frame_time_graph();
        graph.then_some(GRAPH_TICK_MS)
    }

    fn hotkeys(&self) -> (Hotkey, Hotkey) {
        (
            hotkey(self.settings.menu_key),
            hotkey(self.settings.hide_key),
        )
    }

    fn tray_labels(&self) -> [String; 3] {
        let texts = self.texts();
        ["tray.settings", "tray.toggle_overlay", "tray.exit"].map(|key| texts.get(key).to_owned())
    }

    fn handle(&mut self, event: Event) -> bool {
        if !matches!(event, Event::GraphTick) {
            self.menu_image = None;
        }
        let input = match event {
            Event::Tick => {
                self.frames.update();
                self.gpus.update();
                self.system.update(self.frames.process_id);
                self.kernel.update();
                self.refresh();
                self.histories.record(&mut self.snapshot.readings);
                return true;
            }
            Event::GraphTick => {
                self.frames.update();
                self.frames.move_playhead();
                self.move_frame_time_graph();
                return !self.hidden;
            }
            Event::OverlayMoved(position) => {
                self.settings.overlay_position = position;
                self.save();
                return false;
            }
            Event::HideKey => {
                self.hidden = !self.hidden;
                return true;
            }
            Event::MenuKey => {
                self.menu = match &mut self.menu {
                    Some(menu) => {
                        menu.cancel(&mut self.settings);
                        self.save();
                        None
                    }
                    None => {
                        let fonts = self.installed_fonts().iter();
                        let fonts = fonts.map(|(name, _)| name.clone()).collect();
                        Some(Menu::new(self.theme_names(), fonts, self.theme.clone()))
                    }
                };
                return true;
            }
            Event::Key(key) => match input_of(key) {
                Some(input) => input,
                None => return self.paste(),
            },
            Event::Char(ch) if self.can_type(ch) => Input::Char(ch),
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
        let before = matches!(input, Input::Hover { .. }).then(|| menu.pointer_state());
        match menu.handle(input, &mut self.settings, &self.snapshot, &texts) {
            Action::Close => {
                self.menu = None;
                self.save();
                return true;
            }
            Action::ImportTheme(source) => {
                self.import_theme(&source);
                return true;
            }
            Action::Copy(text) => {
                let answer = match spectrack_platform::set_clipboard_text(&text) {
                    true => "info.copied",
                    false => "info.copy_failed",
                };
                menu.set_message(texts.get(answer).to_string());
                return true;
            }
            Action::SaveTheme(theme) => {
                self.save_edited_theme(theme);
                return true;
            }
            Action::ExportTheme => {
                let text = self.theme.to_json(self.settings.theme.as_deref());
                let answer = match spectrack_platform::set_clipboard_text(&text) {
                    true => "theme.exported",
                    false => "info.copy_failed",
                };
                menu.set_message(texts.get(answer).to_string());
                return true;
            }
            Action::Stay => {}
        }
        let changed = before.is_none_or(|before| before != menu.pointer_state());
        if changed {
            // A setting such as the lows changes what the text shows.
            self.refresh();
        }
        changed
    }
}

impl Spectrack {
    /// Types the clipboard's first line into the menu, character by
    /// character, leaving out what the fonts cannot draw.
    fn paste(&mut self) -> bool {
        let Some(text) = spectrack_platform::clipboard_text() else {
            return false;
        };
        let texts = self.texts();
        let Some(menu) = &mut self.menu else {
            return false;
        };
        let line = text.lines().next().unwrap_or_default();
        let any = menu.takes_any_character(&self.settings);
        for ch in line.chars().filter(|&ch| any || self.fonts.can_draw(ch)) {
            menu.handle(Input::Char(ch), &mut self.settings, &self.snapshot, &texts);
        }
        true
    }

    /// A character the fonts draw, or any in a theme's path.
    fn can_type(&self, ch: char) -> bool {
        let any = self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.takes_any_character(&self.settings));
        any || self.fonts.can_draw(ch)
    }

    /// The monospaced fonts installed, looked up once: a font installed
    /// while Spectrack runs shows after a restart.
    fn installed_fonts(&mut self) -> &[(String, PathBuf)] {
        self.installed_fonts
            .get_or_insert_with(spectrack_platform::monospaced_fonts)
    }

    /// The file of an installed font; `None` for Terminus, which is embedded.
    fn font_file(&mut self, font: &FontChoice) -> Option<PathBuf> {
        let FontChoice::Installed(name) = font else {
            return None;
        };
        let fonts = self.installed_fonts();
        let (_, file) = fonts.iter().find(|(installed, _)| installed == name)?;
        Some(file.clone())
    }

    /// The imported themes, for the menu's Theme row.
    fn theme_names(&self) -> Vec<String> {
        spectrack_platform::themes_folder()
            .map(|folder| spectrack_platform::theme_names(&folder))
            .unwrap_or_default()
    }

    /// Reads or downloads the theme, keeps a copy and puts it in use; the
    /// menu says how it went.
    fn import_theme(&mut self, source: &str) {
        let Some(source) = ThemeSource::of(source) else {
            return;
        };
        let texts = self.texts();
        let message = fetch_theme(&source, &texts)
            .and_then(|text| self.keep_theme(&source, &text, &texts))
            .unwrap_or_else(|error| error);
        let names = self.theme_names();
        if let Some(menu) = &mut self.menu {
            menu.set_themes(names);
            menu.set_message(message);
        }
    }

    /// Saves a theme that parses under its own name, else the name of its
    /// file, and selects it.
    fn keep_theme(
        &mut self,
        source: &ThemeSource,
        text: &str,
        texts: &Texts,
    ) -> Result<String, String> {
        let file = ThemeFile::parse(text)
            .map_err(|error| texts.get("theme.invalid").replace("{error}", &error))?;
        let name = file.name.clone().unwrap_or_else(|| source_name(source));
        let stem = theme::file_stem(&name);
        store_theme(&stem, text, texts)?;
        self.settings.theme = Some(stem.clone());
        // A theme imported again under the name in use is read again.
        self.theme_name = None;
        self.save();
        let message = match file.ignored.is_empty() {
            true => texts.get("theme.imported"),
            false => texts.get("theme.imported_ignoring"),
        };
        Ok(message
            .replace("{name}", &stem)
            .replace("{version}", &file.version.to_string())
            .replace("{fields}", &file.ignored.join(", ")))
    }

    /// Saves an edited theme over the imported one in use, or, when the
    /// built-in one is in use, as a new copy that is then in use: the
    /// built-in theme has no file to change (user ruling, 2026-12-14).
    fn save_edited_theme(&mut self, edited: Theme) {
        let texts = self.texts();
        let message = match &self.settings.theme {
            None if edited == Theme::default() => texts.get("theme.default_already").to_string(),
            _ => self
                .write_edited_theme(edited, &texts)
                .unwrap_or_else(|error| error),
        };
        let names = self.theme_names();
        if let Some(menu) = &mut self.menu {
            menu.set_themes(names);
            // The menu took the edit before it was saved: on a failure it
            // goes back to the colors in use.
            menu.set_theme(self.theme.clone());
            menu.set_message(message);
        }
    }

    fn write_edited_theme(&mut self, edited: Theme, texts: &Texts) -> Result<String, String> {
        let stem = match &self.settings.theme {
            Some(stem) => stem.clone(),
            None => theme::free_stem(texts.get("theme.copy_name"), &self.theme_names()),
        };
        store_theme(&stem, &edited.to_json(Some(&stem)), texts)?;
        self.settings.theme = Some(stem.clone());
        self.theme_name = Some(stem.clone());
        self.theme = edited;
        self.save();
        Ok(texts.get("theme.saved").replace("{name}", &stem))
    }

    /// The theme the settings name, read again when they name another; the
    /// built-in one when its file is gone or no longer parses.
    fn load_theme(&mut self) {
        if self.settings.theme == self.theme_name {
            return;
        }
        self.theme_name = self.settings.theme.clone();
        self.theme = self
            .theme_name
            .as_ref()
            .zip(spectrack_platform::themes_folder())
            .and_then(|(stem, folder)| {
                let path = spectrack_platform::theme_path(&folder, stem);
                spectrack_platform::read_limited(&path, THEME_SIZE_LIMIT).ok()
            })
            .and_then(|text| ThemeFile::parse(&text).ok())
            .map(|file| file.theme)
            .unwrap_or_default();
        if let Some(menu) = &mut self.menu {
            menu.set_theme(self.theme.clone());
        }
    }

    /// Saves the settings, as changes are made rather than only at exit, so
    /// a crash or a forced shutdown keeps them. A failed save loses only
    /// this run's changes, so the overlay goes on.
    fn save(&self) {
        let Some(path) = &self.config_path else {
            return;
        };
        let config = Config {
            settings: self.settings.clone(),
            ..Config::default()
        };
        let _ = spectrack_platform::write_config(path, &config.to_json());
    }

    /// Reads every reader's latest values into the snapshot.
    fn refresh(&mut self) {
        self.snapshot = snapshot(
            &self.frames,
            &self.gpus,
            &self.system,
            &self.kernel,
            self.settings.lows,
        );
        // Again at every reading: a profile just put in use may predate a
        // component, which then gets its block there. Not while the menu is
        // open: its pages and rows point at blocks by index, and a block
        // inserted before them would point them at another (review,
        // 2026-12-14); the block comes at the first reading after it closes.
        if self.menu.is_none() {
            self.settings
                .layout
                .add_detected(&self.snapshot.components());
        }
        // Bridged sensors are chosen in the layout, so they are read here.
        let bridged = &self.system.report().bridge;
        self.settings.layout.add_bridged(bridged);
        let readings = bridge::readings(&self.settings.layout, bridged);
        self.snapshot.readings.extend(readings);
        self.histories.apply(&mut self.snapshot.readings);
    }

    /// Only the graph takes the frames that came since the last interval;
    /// the frame time's text waits for the next one.
    fn move_frame_time_graph(&mut self) {
        set_frame_histories(&mut self.snapshot.readings, &self.frames);
    }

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

    /// The fonts for `wanted`, shared with the other window's when it uses
    /// the same ones.
    fn fonts_for(&mut self, wanted: &(u32, FontChoice)) -> Rc<Fonts> {
        if *wanted == self.overlay_font {
            return Rc::clone(&self.overlay_fonts);
        }
        if *wanted == self.menu_font {
            return Rc::clone(&self.fonts);
        }
        Rc::new(fonts(wanted, self.font_file(&wanted.1)))
    }

    fn overlay_image(&self, texts: &Texts) -> Image {
        let settings = &self.settings;
        let overlay = spectrack_ui::overlay(
            &self.snapshot,
            &settings.layout,
            &self.theme,
            texts,
            &settings.menu_key.name(),
        );
        let opacity = Opacity {
            text: settings.text_alpha(),
            graphs: settings.graph_alpha(),
        };
        let alpha = settings.window_alpha(&self.theme);
        self.image(&overlay, &self.overlay_fonts, alpha, opacity)
    }

    fn menu_image(&self, texts: &Texts) -> Option<Image> {
        let menu = self.menu.as_ref()?;
        let screen = menu.screen(&self.settings, &self.snapshot, &self.theme, texts);
        Some(self.image(&screen, &self.fonts, MENU_ALPHA, Opacity::FULL))
    }

    fn image(&self, screen: &Screen, fonts: &Fonts, alpha: u8, opacity: Opacity) -> Image {
        let background = self.theme.background;
        let background = [background.0, background.1, background.2, alpha];
        let canvas = spectrack_render::draw(
            &screen.buffer,
            &screen.primitives,
            fonts,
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

/// Keeps a theme file in the themes folder; the error is the menu's message.
fn store_theme(stem: &str, text: &str, texts: &Texts) -> Result<(), String> {
    let folder = spectrack_platform::themes_folder()
        .ok_or_else(|| texts.get("theme.no_folder").to_string())?;
    spectrack_platform::save_theme(&folder, stem, text).map_err(|error| {
        texts
            .get("theme.not_saved")
            .replace("{error}", &error.to_string())
    })
}

/// The theme's text, or the menu's message for why there is none.
fn fetch_theme(source: &ThemeSource, texts: &Texts) -> Result<String, String> {
    let read = match source {
        ThemeSource::Insecure => return Err(texts.get("theme.not_https").to_string()),
        ThemeSource::File(path) => {
            spectrack_platform::read_limited(Path::new(path), THEME_SIZE_LIMIT)
        }
        ThemeSource::Link(link) => spectrack_platform::download(link, THEME_SIZE_LIMIT),
    };
    read.map_err(|error| match error.kind() {
        std::io::ErrorKind::FileTooLarge => texts
            .get("theme.too_large")
            .replace("{limit}", &(THEME_SIZE_LIMIT / 1024).to_string()),
        _ => texts
            .get("theme.unreadable")
            .replace("{error}", &error.to_string()),
    })
}

/// The file name of a theme's path or link without `.json`, for a theme
/// that gives no name of its own.
fn source_name(source: &ThemeSource) -> String {
    let path = match source {
        ThemeSource::File(path) => path.as_str(),
        ThemeSource::Link(link) => link.split(['?', '#']).next().unwrap_or(link),
        ThemeSource::Insecure => "",
    };
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.strip_suffix(".json").unwrap_or(file).to_string()
}

/// `None` for Ctrl+V, which types the clipboard instead: see `paste`.
fn input_of(key: Key) -> Option<Input> {
    let input = match key {
        Key::Up => Input::Up,
        Key::Down => Input::Down,
        Key::Left => Input::Left,
        Key::Right => Input::Right,
        Key::Enter => Input::Enter,
        Key::Escape => Input::Escape,
        Key::ShiftUp => Input::MoveUp,
        Key::ShiftDown => Input::MoveDown,
        Key::Backspace => Input::Backspace,
        Key::Paste => return None,
    };
    Some(input)
}

/// Frames from PresentMon, kept for the program in focus.
struct Frames {
    /// `None` when PresentMon could not start, such as when it is missing.
    presentmon: Option<PresentMon>,
    /// Read from PresentMon's first line.
    columns: Option<Columns>,
    capture: Capture,
    support: Support,
    /// The program in focus, kept while Spectrack's own menu has the focus.
    process_id: Option<u32>,
    /// Plays the frames back at their own pace, see `Playback`.
    playback: Playback,
    /// The frame-time graph shows the frames presented by then.
    graph_until_ms: f64,
    /// When the playhead last moved.
    graph_moved: Option<Instant>,
}

impl Frames {
    fn start() -> Self {
        let presentmon = PresentMon::start().ok();
        Self {
            support: if presentmon.is_some() {
                Support::Yes
            } else {
                Support::Unsupported
            },
            presentmon,
            columns: None,
            capture: Capture::default(),
            process_id: None,
            playback: Playback::default(),
            graph_until_ms: 0.0,
            graph_moved: None,
        }
    }

    /// Takes the frames PresentMon wrote since the last update.
    fn update(&mut self) {
        if let Some(presentmon) = &mut self.presentmon {
            for line in presentmon.lines() {
                match &self.columns {
                    Some(columns) => columns
                        .parse(&line)
                        .into_iter()
                        .for_each(|present| self.capture.push(present)),
                    None => self.columns = Columns::from_header(&line),
                }
            }
            self.support = match presentmon.status() {
                FramesStatus::Running => Support::Yes,
                FramesStatus::Stopped => Support::Unsupported,
            };
        }
        let own = std::process::id();
        if let Some(focus) = spectrack_platform::foreground_process_id().filter(|&id| id != own) {
            self.process_id = Some(focus);
        }
    }

    /// Moves the frame-time graph's playhead on by the time that passed.
    fn move_playhead(&mut self) {
        let now = Instant::now();
        let elapsed_ms = self
            .graph_moved
            .map_or(0.0, |before| (now - before).as_secs_f64() * 1000.0);
        self.graph_moved = Some(now);
        self.graph_until_ms = self.playback.advance(elapsed_ms, self.capture.newest_ms());
    }

    fn summary(&self, lows: Lows) -> Option<ProcessSummary> {
        self.capture.summary(self.process_id?, lows)
    }

    fn history(&self) -> Vec<f32> {
        self.process_id.map_or_else(Vec::new, |id| {
            self.capture.latest(id, GRAPH_FRAMES, self.graph_until_ms)
        })
    }

    fn generated_history(&self) -> Vec<f32> {
        self.process_id.map_or_else(Vec::new, |id| {
            self.capture
                .latest_generated(id, GRAPH_FRAMES, self.graph_until_ms)
        })
    }
}

/// The frame-time graph's two series: the game's frames on the frame
/// time's reading, the generated ones on frame generation's.
fn set_frame_histories(readings: &mut [Reading], frames: &Frames) {
    for reading in readings.iter_mut() {
        match (reading.component.kind, reading.metric) {
            (Kind::Frames, Metric::FrameTime) => reading.history = frames.history(),
            (Kind::Frames, Metric::FrameGeneration) => {
                reading.history = frames.generated_history();
            }
            _ => {}
        }
    }
}

/// Every frames metric of the program in focus; `—` for what it lacks.
fn frame_readings(summary: Option<&ProcessSummary>, support: Support) -> Vec<Reading> {
    let reading = |metric: Metric, value: Option<Value>| Reading {
        component: Component::first(Kind::Frames),
        metric,
        support,
        value,
        history: Vec::new(),
    };
    let number = |metric: Metric, pick: fn(&ProcessSummary) -> Option<f32>| {
        reading(metric, summary.and_then(pick).map(Value::Number))
    };
    vec![
        number(Metric::Fps, |s| s.frames.fps),
        number(Metric::FrameGeneration, |s| s.displayed_fps),
        number(Metric::FrameTime, |s| s.frames.frame_time_ms),
        number(Metric::Low1, |s| s.frames.low_1_fps),
        number(Metric::Low01, |s| s.frames.low_01_fps),
        number(Metric::DisplayLatency, |s| s.display_latency_ms),
        number(Metric::ClickLatency, |s| s.click_latency_ms),
        number(Metric::PcLatency, |s| s.pc_latency_ms),
        number(Metric::GpuBusy, |s| s.gpu_busy_ms),
        number(Metric::DroppedFrames, |s| Some(s.dropped as f32)),
        reading(
            Metric::PresentMode,
            summary.map(|s| Value::Text(s.present_mode.clone())),
        ),
    ]
}

/// Frames of the program in focus, the CPU, the GPUs, memory, disks, the
/// network and the kernel.
fn snapshot(
    frames: &Frames,
    gpus: &GpuReader,
    system: &SystemReader,
    kernel: &KernelReader,
    lows: Lows,
) -> Snapshot {
    let summary = frames.summary(lows);
    let reading = |kind: Kind, metric: Metric, value: Option<Value>| Reading {
        component: Component::first(kind),
        metric,
        support: Support::Yes,
        value,
        history: Vec::new(),
    };

    let text = |kind: Kind, metric: Metric, text: Option<&str>| {
        reading(kind, metric, text.map(|text| Value::Text(text.to_string())))
    };
    let program = summary.as_ref().map(|s| s.application.as_str());
    let mut readings = frame_readings(summary.as_ref(), frames.support);
    set_frame_histories(&mut readings, frames);
    let report = system.report();
    let cpu_input = CpuInput {
        counters: report.counters.as_ref(),
        sensors: &report.sensors,
    };
    readings.extend(cpu::readings(Component::first(Kind::Cpu), &cpu_input));
    let (gpu_readings, gpu_names) = gpu_readings(gpus, frames.process_id);
    readings.extend(gpu_readings);
    readings.extend(memory::readings(
        Component::first(Kind::Memory),
        report.memory.as_ref(),
        frames.process_id,
    ));
    readings.extend([
        text(Kind::Program, Metric::Executable, program),
        text(
            Kind::Program,
            Metric::GraphicsApi,
            summary.as_ref().map(|s| s.runtime.as_str()),
        ),
        text(
            Kind::Spectrack,
            Metric::FileVersion,
            Some(env!("CARGO_PKG_VERSION")),
        ),
    ]);
    let mut names = vec![(
        Component::first(Kind::Cpu),
        cpu::display_name(&report.cpu.brand),
    )];
    names.extend(gpu_names);
    let (system_readings, disk_names) = system_readings(report, kernel.input(), frames.process_id);
    readings.extend(system_readings);
    names.extend(disk_names);
    names.extend(program.map(|name| (Component::first(Kind::Program), name.to_string())));
    Snapshot { names, readings }
}

/// The game's page faults, each disk, the network, the kernel's
/// routines, the motherboard, the memory modules and Windows' own
/// counters and Bluetooth charges; `game` is the program in focus.
fn system_readings(
    report: &SystemReport,
    trace: kernel::Input,
    game: Option<u32>,
) -> (Vec<Reading>, Vec<(Component, String)>) {
    let ram = Component::first(Kind::Memory);
    let dimms = report.dimms.as_deref().map_err(|support| *support);
    let mut readings = vec![
        kernel::fault_reading(ram, trace, game),
        dimm::reading(ram, dimms),
    ];
    let mut names = Vec::new();
    for (index, sample) in report.disks.iter().enumerate() {
        let component = Component {
            kind: Kind::Disk,
            index: index as u16,
        };
        readings.extend(disk::readings(component, sample));
        readings.extend(kernel::disk_readings(component, trace, sample.number, game));
        names.push((component, sample.name.clone()));
    }
    let network = Component::first(Kind::Network);
    readings.extend(kernel::network_readings(network, trace, game));
    let tcp_now = report.tcp.as_deref().map_err(|support| *support);
    readings.extend(tcp::readings(network, tcp_now, &report.tcp_before));
    readings.extend(kernel::latency_readings(
        Component::first(Kind::Kernel),
        trace,
    ));
    let motherboard = Component::first(Kind::Board);
    let chip = report.board.as_ref().map_err(|support| *support);
    readings.extend(board::readings(motherboard, chip));
    let smu = report.smu.as_ref().map_err(|support| *support);
    readings.extend(smu::readings(Component::first(Kind::Cpu), smu));
    names.extend(
        chip.ok()
            .map(|sample| (motherboard, board::chip_name(sample.chip))),
    );
    readings.extend(windows::readings(
        Component::first(Kind::Windows),
        report.windows.as_deref(),
    ));
    let (charges, devices) = battery::readings(&report.batteries);
    readings.extend(charges);
    names.extend(devices);
    (readings, names)
}

/// Every metric of each GPU NVML found, in NVML's order; `game` is the
/// program in focus, for its share of the GPU.
fn gpu_readings(gpus: &GpuReader, game: Option<u32>) -> (Vec<Reading>, Vec<(Component, String)>) {
    let report = gpus.report();
    let mut readings = Vec::new();
    let mut names = Vec::new();
    for (index, device) in report.devices.iter().enumerate() {
        let component = Component {
            kind: Kind::Gpu,
            index: index as u16,
        };
        let input = GpuInput {
            sample: &device.sample,
            counters: report.counters.as_ref(),
            luid: device.luid.as_deref(),
            game,
        };
        readings.extend(gpu::readings(component, &input));
        names.push((component, gpu::display_name(&device.sample.name)));
    }
    (readings, names)
}

/// The fonts for a grid font `height` pixels tall. An installed font comes
/// from `file`; one that is gone or cannot be read is drawn with Terminus
/// Bold rather than stopping the overlay.
fn fonts((height, font): &(u32, FontChoice), file: Option<PathBuf>) -> Fonts {
    file.and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| Fonts::installed(&bytes, *height))
        .unwrap_or_else(|| Fonts::terminus(*height, *font != FontChoice::TerminusNormal))
}

fn hotkey(shortcut: Shortcut) -> Hotkey {
    Hotkey {
        control: shortcut.control,
        key: VK_F1 + u16::from(shortcut.function) - 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A graph with fewer frames than bars leaves its left part empty.
    #[test]
    fn the_frame_time_graph_holds_a_bar_for_each_place_at_every_terminus_size() {
        let texts = Texts::load(Language::En);
        let layout = Settings::default().layout;
        let screen = spectrack_ui::overlay(
            &Snapshot::default(),
            &layout,
            &Theme::default(),
            &texts,
            "F10",
        );
        let columns = u32::from(screen.buffer.area.width);
        for (height, _) in [100, 125, 150].map(overlay_size) {
            let fonts = Fonts::terminus(height, true);
            let bars = columns * fonts.cell_width() / (fonts.bar_width() + fonts.bar_gap());
            assert!(bars as usize <= GRAPH_FRAMES, "{height} px: {bars} bars");
        }
    }

    #[test]
    fn a_theme_without_a_name_takes_its_file_name() {
        let file = ThemeSource::File(r"C:\Temas\noite.json".into());
        assert_eq!(source_name(&file), "noite");
        let link = ThemeSource::Link("https://example.com/t/dia.json?raw=1#x".into());
        assert_eq!(source_name(&link), "dia");
        assert_eq!(source_name(&ThemeSource::File("tarde".into())), "tarde");
    }

    #[test]
    fn function_keys_map_to_their_virtual_key_codes() {
        let f10 = Shortcut {
            control: true,
            function: 10,
        };
        assert_eq!(
            hotkey(f10),
            Hotkey {
                control: true,
                key: 0x79
            }
        );
        let f1 = Shortcut {
            control: false,
            function: 1,
        };
        assert_eq!(hotkey(f1).key, 0x70);
    }
}
