//! The settings menu, laid out after `configurações.png`: title and tabs, the
//! tab's subtitle with the selected row's position, one row per setting, the
//! selected setting's description and the shortcut footer.
//!
//! In the Statistics tab each block and metric opens a page of its own
//! settings, and Shift+Up/Down reorders them; in a [ + ] list, typing
//! searches it. The Profiles tab keeps what the overlay shows under a name.
//! A row does one thing on Enter: open a page, change a setting or start
//! typing, never two of them.

use crate::overlay::{self, LABEL_MAX, WIDTH as OVERLAY_WIDTH};
use crate::{Screen, width};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Style};
use spectrack_core::display::{self, COLORS, Graph, Item, Layout, Size, Title};
use spectrack_core::format::MISSING;
use spectrack_core::frames::Lows;
use spectrack_core::i18n::Texts;
use spectrack_core::reading::{Component, Kind, Metric, Reading, Snapshot, Support, Value};
use spectrack_core::settings::{Anchor, FontChoice, ProfileName, Setting, Settings};
use spectrack_core::theme::{COLOR_NAMES, Rgb, Theme};
use spectrack_render::Primitive;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

/// Leaves the value column 50 cells, enough for most device names HWiNFO
/// gives, and fits the Portuguese footer and descriptions with a margin.
const WIDTH: u16 = 90;
const ROWS_TOP: u16 = 2;
/// Rows shown at once: the Statistics tab of `Layout::default` (four block
/// headers and twelve metrics) fits whole; longer lists scroll. The menu
/// keeps this size everywhere.
const MAX_ROWS: u16 = 16;
/// Rows one notch of the wheel scrolls: Windows' default for
/// "lines to scroll at a time".
const WHEEL_ROWS: usize = 3;
const DESCRIPTION_Y: u16 = ROWS_TOP + MAX_ROWS + 1;
const FOOTER_Y: u16 = DESCRIPTION_Y + 3;
const HEIGHT: u16 = FOOTER_Y + 1;
const LABEL_X: u16 = 2;
/// A name of up to 37 columns fits before its value: 350 of the 358 sensor
/// names HWiNFO 8.60 gave in Portuguese on the Ryzen 7 9800X3D and RTX 4070
/// SUPER machine (2026-12-14). At 32, 51 of them were cut.
const VALUE_X: u16 = 40;
/// Columns a row's label may take, leaving a space before its value. Our
/// own names are tested to fit; a sensor named by HWiNFO or AIDA64 may not,
/// and is cut here rather than left showing past a shorter value.
const LABEL_WIDTH: u16 = VALUE_X - LABEL_X - 1;
const TAB_GAP: u16 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    General,
    Stats,
    Profiles,
    Info,
}

const TABS: [Tab; 4] = [Tab::General, Tab::Stats, Tab::Profiles, Tab::Info];

impl Tab {
    fn rows(self, settings: &Settings) -> Vec<Row> {
        let layout = &settings.layout;
        match self {
            Tab::General => vec![
                Row::Setting(Setting::Language),
                Row::Setting(Setting::UpdateInterval),
                Row::Setting(Setting::WindowOpacity),
                Row::Setting(Setting::TextOpacity),
                Row::Setting(Setting::GraphOpacity),
                Row::Setting(Setting::OverlayScale),
                Row::Setting(Setting::MenuScale),
                Row::Setting(Setting::Lows),
                Row::Setting(Setting::MenuKey),
                Row::Setting(Setting::HideKey),
                Row::Setting(Setting::Anchor),
                Row::Open(Target::Personalization),
            ],
            Tab::Profiles => (0..settings.profiles.len())
                .map(|profile| Row::Open(Target::Profile(profile)))
                .chain([Row::Edit(Field::NewProfile)])
                .collect(),
            // Every block ends with its [ + ], and the list with the [ + ] that
            // makes a category (2026-12-13).
            Tab::Stats => layout
                .blocks
                .iter()
                .enumerate()
                .flat_map(|(block, b)| {
                    let items = (0..b.items.len()).map(move |item| Target::Item(block, item));
                    std::iter::once(Target::Block(block))
                        .chain(items)
                        .chain([Target::Add(block)])
                        .map(Row::Open)
                })
                .chain([Row::Edit(Field::NewCategory)])
                .collect(),
            Tab::Info => info_lines(&layout.detected)
                .into_iter()
                .map(Row::Copy)
                .collect(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tab::General => "menu.tab.general",
            Tab::Stats => "menu.tab.stats",
            Tab::Profiles => "menu.tab.profiles",
            Tab::Info => "menu.tab.info",
        }
    }
}

/// A line of the Info tab, which Enter copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Info {
    /// A component of the system and the name it was detected by.
    Name(Component),
    /// Memory installed.
    Ram,
    /// A text reading of the program in focus or of Spectrack.
    Text(Component, Metric),
    /// Every line, then the metrics that could not be read, to paste when
    /// asking for help.
    All,
}

/// The system's components as detected, then the program in focus and
/// Spectrack, then Copy all. A component detected once keeps its line, with
/// `—` while it gives no name, so the list does not shift under the cursor.
fn info_lines(detected: &[Component]) -> Vec<Info> {
    let system = detected
        .iter()
        .filter_map(|&component| match component.kind {
            Kind::Cpu | Kind::Gpu | Kind::Disk | Kind::Board | Kind::Battery => {
                Some(Info::Name(component))
            }
            Kind::Memory => Some(Info::Ram),
            _ => None,
        });
    let program = detected.iter().flat_map(|&component| match component.kind {
        Kind::Program => [Metric::Executable, Metric::FileVersion, Metric::GraphicsApi]
            .map(|metric| Info::Text(component, metric))
            .to_vec(),
        Kind::Spectrack => vec![Info::Text(component, Metric::FileVersion)],
        _ => Vec::new(),
    });
    system.chain(program).chain([Info::All]).collect()
}

fn info_label(info: Info, layout: &Layout, texts: &Texts) -> String {
    match info {
        Info::Name(component) => component_label(component, layout, texts),
        Info::Ram => texts.get("block.memory").to_string(),
        Info::Text(component, metric) => metric_name(component, metric, texts),
        Info::All => texts.get("info.copy_all").to_string(),
    }
}

fn info_value(info: Info, snapshot: &Snapshot) -> String {
    let value = match info {
        Info::Name(component) => snapshot.name(component).map(str::to_string),
        Info::Ram => {
            let ram = snapshot.reading(Component::first(Kind::Memory), Metric::Memory);
            match ram.and_then(|reading| reading.value.as_ref()) {
                Some(Value::Ratio { total, .. }) => Some(format!("{total:.1} GB")),
                _ => None,
            }
        }
        Info::Text(component, metric) => match snapshot.reading(component, metric) {
            Some(Reading {
                value: Some(Value::Text(text)),
                ..
            }) => Some(text.clone()),
            _ => None,
        },
        Info::All => return String::new(),
    };
    value.unwrap_or_else(|| MISSING.to_string())
}

/// What Enter on an Info line puts on the clipboard.
fn info_copy(info: Info, layout: &Layout, snapshot: &Snapshot, texts: &Texts) -> String {
    let line = |info| {
        let label = info_label(info, layout, texts);
        format!("{label}: {}", info_value(info, snapshot))
    };
    if info != Info::All {
        return line(info);
    }
    let lines: Vec<String> = info_lines(&layout.detected)
        .into_iter()
        .filter(|info| *info != Info::All)
        .map(line)
        .collect();
    let not_read: Vec<String> = snapshot
        .readings
        .iter()
        .filter_map(|reading| {
            let why = support_key(reading.support)?;
            let component = component_label(reading.component, layout, texts);
            let metric = metric_name(reading.component, reading.metric, texts);
            Some(format!("{component} / {metric}: {}", texts.get(why)))
        })
        .collect();
    let mut text = lines.join("\n");
    if !not_read.is_empty() {
        text += &format!(
            "\n\n{}\n{}",
            texts.get("info.not_read"),
            not_read.join("\n")
        );
    }
    text
}

/// Why a metric cannot be read; `None` when it can.
fn support_key(support: Support) -> Option<&'static str> {
    match support {
        Support::Yes => None,
        Support::Unsupported => Some("support.unsupported"),
        Support::NeedsAdmin => Some("support.needs_admin"),
        Support::NeedsPawnIo => Some("support.needs_pawnio"),
    }
}

/// A block or one of its metrics, as indexed in `Layout`, or a profile, as
/// indexed in `Settings::profiles`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Block(usize),
    Item(usize, usize),
    /// The [ + ] of a block: the metrics it can add.
    Add(usize),
    Profile(usize),
    /// The theme, its import and export, and the font (user ruling, 2026-12-14).
    Personalization,
    /// The colors of the theme in use, under Personalization.
    ThemeColors,
}

/// What Enter does at once on a row of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    /// Adds the metric at this index of `Layout::addable` to the block.
    Add(usize, usize),
    DeleteBlock(usize),
    DeleteItem(usize, usize),
    UseProfile(usize),
    DeleteProfile(usize),
    /// Copies the theme in use, as a file, to the clipboard.
    ExportTheme,
    /// Puts the default colors back in the theme being edited.
    ResetTheme,
}

/// A text the user types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Label(usize, usize),
    Title(usize),
    /// An item's color as `#RRGGBB`.
    Color(usize, usize),
    /// The name of a category to make.
    NewCategory,
    ProfileName(usize),
    /// The name of a profile to make.
    NewProfile,
    /// A theme file or link, which the app imports.
    ImportTheme,
    /// A color of the theme, by its index in `COLOR_NAMES`, as `#RRGGBB`.
    ThemeColor(usize),
    /// The theme's background opacity, 0 to 255.
    ThemeAlpha,
}

/// What Enter does on a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Setting(Setting),
    Open(Target),
    Edit(Field),
    Do(Command),
    Copy(Info),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Page {
    target: Target,
    row: usize,
    top: usize,
}

/// Keys and clicks the menu understands. A click is in cells of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    /// Shift+Up and Shift+Down: move the selected block or metric.
    MoveUp,
    MoveDown,
    Backspace,
    Char(char),
    Click {
        column: u16,
        row: u16,
    },
    /// The pointer moved to this cell.
    Hover {
        column: u16,
        row: u16,
    },
    /// Wheel notches with the pointer at this cell; positive scrolls toward
    /// the end of the list.
    Wheel {
        notches: i16,
        column: u16,
        row: u16,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Stay,
    Close,
    /// Import the theme at this path or link, and answer with `set_message`.
    ImportTheme(String),
    /// Put this text on the clipboard, and answer with `set_message`.
    Copy(String),
    /// Save this theme in place of the one in use, or as an editable copy
    /// of the built-in one, and answer with `set_message`.
    SaveTheme(Theme),
    /// Copy the theme in use to the clipboard, and answer with `set_message`.
    ExportTheme,
}

/// Which tab and row are selected, the first row shown, the page open over
/// the list, the text being typed, and the settings from before the open
/// choice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    tab: usize,
    row: usize,
    top: usize,
    page: Option<Page>,
    editing: Option<String>,
    choosing: Option<Box<Settings>>,
    /// Typed in a [ + ] list, and the metrics it found.
    search: String,
    found: Vec<(Component, Metric)>,
    /// The imported themes and the monospaced fonts installed, by name, as
    /// they were when the menu opened.
    themes: Vec<String>,
    fonts: Vec<String>,
    /// The theme in use, as the colors page shows and edits it.
    theme: Theme,
    /// The app's answer to the last action, until the next input.
    message: Option<String>,
}

impl Menu {
    /// The menu as it opens, offering these imported themes and installed
    /// fonts besides the built-in ones, with the theme in use.
    pub fn new(themes: Vec<String>, fonts: Vec<String>, theme: Theme) -> Self {
        Self {
            themes,
            fonts,
            theme,
            ..Self::default()
        }
    }

    /// Shows the app's answer to an action on the line under the
    /// description, until the next input.
    pub fn set_message(&mut self, text: String) {
        self.message = Some(text);
    }

    /// The imported themes, again after an import added one.
    pub fn set_themes(&mut self, themes: Vec<String>) {
        self.themes = themes;
    }

    /// The theme in use, again after it was changed, saved or chosen.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// While a theme's path or link is typed, a character the fonts cannot
    /// draw is still taken: a Chinese user's folders have Chinese names,
    /// which the embedded Unifont subset does not hold.
    pub fn takes_any_character(&self, settings: &Settings) -> bool {
        self.editing.is_some() && self.selected(settings) == Row::Edit(Field::ImportTheme)
    }

    /// What a pointer move can change: the selection, the scroll and the
    /// message it clears. Compared before and after a move to tell whether
    /// the menu needs drawing again, as moves come in floods and cloning
    /// the whole menu for each cost more than the comparison saves.
    pub fn pointer_state(&self) -> impl PartialEq + use<> {
        (
            self.tab,
            self.row,
            self.top,
            self.page,
            self.message.is_some(),
        )
    }

    /// Undoes a choice still open, as when the menu closes by its key in the
    /// middle of one, so a previewed value is not saved. A move of the
    /// overlay made meanwhile is the user's and stays.
    pub fn cancel(&mut self, settings: &mut Settings) {
        if let Some(before) = self.choosing.take() {
            let position = settings.overlay_position;
            *settings = *before;
            settings.overlay_position = position;
        }
    }

    /// Up and Down move between rows, Left and Right between tabs, both
    /// stopping at the ends; Enter acts on the selected row and Esc goes back
    /// one level. A click selects a tab or a row, and a click on the selected
    /// row acts on it. The pointer selects the row under it, but not a tab,
    /// and not while a choice is open or text is typed; the wheel scrolls
    /// the list under the same rule (user ruling, 2026-12-13). Enter on a
    /// setting opens it as a choice: see `choose`.
    pub fn handle(
        &mut self,
        input: Input,
        settings: &mut Settings,
        snapshot: &Snapshot,
        texts: &Texts,
    ) -> Action {
        let action = self.react(input, settings, snapshot, texts);
        self.keep_selection_shown(settings);
        action
    }

    fn react(
        &mut self,
        input: Input,
        settings: &mut Settings,
        snapshot: &Snapshot,
        texts: &Texts,
    ) -> Action {
        self.message = None;
        if self.editing.is_some() {
            return self.type_text(input, settings);
        }
        if self.choosing.is_some() && self.choose(input, settings, snapshot, texts) {
            return Action::Stay;
        }
        if self.search(input, settings, texts) {
            return Action::Stay;
        }
        match input {
            Input::Up => *self.cursor() = self.position().saturating_sub(1),
            Input::Down => {
                let last = self.rows(settings).len() - 1;
                *self.cursor() = (self.position() + 1).min(last);
            }
            Input::Left if self.page.is_none() => self.select_tab(self.tab.saturating_sub(1)),
            Input::Right if self.page.is_none() => {
                self.select_tab((self.tab + 1).min(TABS.len() - 1));
            }
            Input::Enter => return self.activate(settings, snapshot, texts),
            Input::Escape if self.page.is_some() => {
                self.page = self.page.and_then(|page| parent(page, settings));
            }
            Input::Escape => return Action::Close,
            Input::MoveUp => self.move_row(true, settings),
            Input::MoveDown => self.move_row(false, settings),
            Input::Click { column, row } => {
                return self.click(column, row, settings, snapshot, texts);
            }
            Input::Hover { row, .. } => {
                if let Some(index) = self.row_at(row, settings) {
                    *self.cursor() = index;
                }
            }
            Input::Wheel { notches, row, .. } => self.scroll(notches, row, settings),
            Input::Left | Input::Right | Input::Backspace | Input::Char(_) => {}
        }
        Action::Stay
    }

    pub fn screen(
        &self,
        settings: &Settings,
        snapshot: &Snapshot,
        theme: &Theme,
        texts: &Texts,
    ) -> Screen {
        let layout = &settings.layout;
        let mut buffer = Buffer::empty(Rect::new(0, 0, WIDTH, HEIGHT));
        buffer.set_style(
            Rect::new(0, 0, WIDTH, 1),
            Style::new().bg(color(theme.menu_header)),
        );
        put(&mut buffer, 1, 0, texts.get("menu.title"), theme.strong);
        for (index, (tab, span)) in TABS.iter().zip(tab_spans(texts)).enumerate() {
            let label = texts.get(tab.key());
            let (text, rgb) = if index == self.tab {
                (format!("[{label}]"), theme.value)
            } else {
                (format!(" {label} "), theme.text)
            };
            put(&mut buffer, span.start, 0, &text, rgb);
        }

        put(
            &mut buffer,
            1,
            1,
            &self.subtitle(settings, texts),
            theme.text,
        );
        let rows = self.rows(settings);
        let counter = format!("{}/{}", self.position() + 1, rows.len());
        put(
            &mut buffer,
            WIDTH - 1 - width(&counter),
            1,
            &counter,
            theme.text,
        );
        self.draw_rows(&mut buffer, &rows, settings, snapshot, theme, texts);

        let description = description_key(self.selected(settings), layout, snapshot);
        put(
            &mut buffer,
            1,
            DESCRIPTION_Y,
            texts.get(description),
            theme.strong,
        );
        put(
            &mut buffer,
            1,
            DESCRIPTION_Y + 1,
            self.message
                .as_deref()
                .unwrap_or(texts.get("menu.applies_now")),
            theme.note,
        );
        let footer = texts
            .get(self.footer_key())
            .replace("{key}", &settings.menu_key.name())
            .replace("{hide}", &settings.hide_key.name());
        put(&mut buffer, 1, FOOTER_Y, &footer, theme.text);

        let separators = [1, FOOTER_Y - 1].map(|y| Primitive::Line {
            area: Rect::new(0, y, WIDTH, 1),
            segments: Vec::new(),
            track: color(theme.separator),
        });
        Screen {
            buffer,
            primitives: separators.into(),
        }
    }

    fn draw_rows(
        &self,
        buffer: &mut Buffer,
        rows: &[Row],
        settings: &Settings,
        snapshot: &Snapshot,
        theme: &Theme,
        texts: &Texts,
    ) {
        let layout = &settings.layout;
        let top = self.first_shown();
        for (index, row) in rows.iter().enumerate().skip(top).take(MAX_ROWS.into()) {
            let y = ROWS_TOP + (index - top) as u16;
            let selected = index == self.position();
            if selected {
                buffer.set_style(
                    Rect::new(0, y, WIDTH, 1),
                    Style::new().bg(color(theme.selection)),
                );
            }
            buffer.set_stringn(
                LABEL_X,
                y,
                label(*row, settings, texts),
                LABEL_WIDTH.into(),
                Style::new().fg(color(theme.strong)),
            );
            let (value, rgb) = match (&self.editing, selected) {
                (Some(text), true) => (
                    tail(&format!("{text}_"), WIDTH - VALUE_X - 1).to_string(),
                    theme.value,
                ),
                (None, true) if self.choosing.is_some() => {
                    let shown = value(*row, settings, snapshot, &self.theme, texts);
                    (format!("< {shown} >"), theme.value)
                }
                _ if support(*row, layout, snapshot) != Support::Yes => (
                    value(*row, settings, snapshot, &self.theme, texts),
                    theme.text,
                ),
                _ => (
                    value(*row, settings, snapshot, &self.theme, texts),
                    theme.value,
                ),
            };
            put(buffer, VALUE_X, y, &value, rgb);
        }
    }

    fn rows(&self, settings: &Settings) -> Vec<Row> {
        match self.page {
            Some(Page {
                target: Target::Add(block),
                ..
            }) if !self.search.is_empty() => self.found_rows(block, settings),
            Some(page) => page_rows(page.target, settings),
            None => TABS[self.tab].rows(settings),
        }
    }

    /// The metrics last found that the block can still add, kept by what
    /// they are rather than where, since the list can grow between keys.
    fn found_rows(&self, block: usize, settings: &Settings) -> Vec<Row> {
        let addable = settings.layout.addable(block);
        let rows: Vec<Row> = (addable.iter().enumerate())
            .filter(|(_, item)| self.found.contains(&(item.component, item.metric)))
            .map(|(index, _)| Row::Do(Command::Add(block, index)))
            .collect();
        if rows.is_empty() {
            return page_rows(Target::Add(block), settings);
        }
        rows
    }

    fn position(&self) -> usize {
        self.page.map_or(self.row, |page| page.row)
    }

    /// The first row shown of a list longer than `MAX_ROWS`.
    fn first_shown(&self) -> usize {
        self.page.map_or(self.top, |page| page.top)
    }

    fn cursor(&mut self) -> &mut usize {
        match &mut self.page {
            Some(page) => &mut page.row,
            None => &mut self.row,
        }
    }

    fn first_shown_mut(&mut self) -> &mut usize {
        match &mut self.page {
            Some(page) => &mut page.top,
            None => &mut self.top,
        }
    }

    /// Scrolls just far enough to show the selection, and no further than
    /// the list's end, so keys move the view only at its edges.
    fn keep_selection_shown(&mut self, settings: &Settings) {
        let shown = usize::from(MAX_ROWS);
        let last_top = self.rows(settings).len().saturating_sub(shown);
        let position = self.position();
        let top = self
            .first_shown()
            .clamp((position + 1).saturating_sub(shown), position)
            .min(last_top);
        *self.first_shown_mut() = top;
    }

    /// The selection goes to the row now under the pointer, as a move of the
    /// pointer would, or stays in view when the pointer is off the rows.
    fn scroll(&mut self, notches: i16, pointer_row: u16, settings: &Settings) {
        let shown = usize::from(MAX_ROWS);
        let last_top = self.rows(settings).len().saturating_sub(shown);
        let rows = isize::from(notches) * WHEEL_ROWS as isize;
        let top = self.first_shown().saturating_add_signed(rows).min(last_top);
        *self.first_shown_mut() = top;
        let kept = self.position().clamp(top, top + shown - 1);
        *self.cursor() = self.row_at(pointer_row, settings).unwrap_or(kept);
    }

    fn selected(&self, settings: &Settings) -> Row {
        self.rows(settings)[self.position()]
    }

    fn select_tab(&mut self, tab: usize) {
        self.page = None;
        if tab != self.tab {
            self.tab = tab;
            self.row = 0;
        }
    }

    /// While a choice is open, Left and Right step it and the change shows at
    /// once; Enter keeps it and Esc puts back the value from before. A click
    /// on its `<` or `>` steps it, elsewhere on its row keeps it, and on
    /// another row keeps it and goes on as a usual click. Returns whether
    /// `input` was used up.
    fn choose(
        &mut self,
        input: Input,
        settings: &mut Settings,
        snapshot: &Snapshot,
        texts: &Texts,
    ) -> bool {
        let Row::Setting(setting) = self.selected(settings) else {
            return false;
        };
        let forward = match input {
            Input::Left => false,
            Input::Right => true,
            Input::Escape => {
                self.cancel(settings);
                return true;
            }
            Input::Click { column, row } if row == self.selected_y() => {
                let shown = value(
                    Row::Setting(setting),
                    settings,
                    snapshot,
                    &self.theme,
                    texts,
                );
                match arrow_at(column, &shown) {
                    Some(forward) => forward,
                    None => return self.choosing.take().is_some(),
                }
            }
            Input::Click { .. } => return self.choosing.take().is_none(),
            Input::Enter => return self.choosing.take().is_some(),
            _ => return true,
        };
        match setting {
            Setting::Theme => settings.step_theme(&self.themes, forward),
            Setting::Font => settings.step_font(&self.fonts, forward),
            _ => settings.step(setting, forward),
        }
        true
    }

    /// Where the selected row is drawn.
    fn selected_y(&self) -> u16 {
        ROWS_TOP + (self.position() - self.first_shown()) as u16
    }

    fn activate(&mut self, settings: &mut Settings, snapshot: &Snapshot, texts: &Texts) -> Action {
        let layout = &settings.layout;
        match self.selected(settings) {
            Row::Copy(info) => return Action::Copy(info_copy(info, layout, snapshot, texts)),
            Row::Setting(_) => self.choosing = Some(Box::new(settings.clone())),
            // Also an item this machine cannot read: its page is the only
            // way to delete it on its own.
            Row::Open(target) => {
                if !page_rows(target, settings).is_empty() {
                    self.search.clear();
                    self.page = Some(Page {
                        target,
                        row: 0,
                        top: 0,
                    });
                }
            }
            Row::Edit(field) => self.editing = Some(field_text(field, settings, &self.theme)),
            Row::Do(command) => return self.run(command, settings),
        }
        Action::Stay
    }

    /// Adds, deletes or puts a profile in use, then goes back to the list,
    /// whose cursor stays in place: on the added metric, or on what followed
    /// the deleted row. The theme commands stay on their page and hand the
    /// theme to the app.
    fn run(&mut self, command: Command, settings: &mut Settings) -> Action {
        match command {
            Command::ExportTheme => return Action::ExportTheme,
            Command::ResetTheme => {
                self.theme = Theme::default();
                return Action::SaveTheme(self.theme.clone());
            }
            Command::Add(block, index) => {
                let item = settings.layout.addable(block).swap_remove(index);
                settings.add_item(block, item);
            }
            Command::DeleteBlock(block) => settings.delete_block(block),
            Command::DeleteItem(block, item) => settings.delete_item(block, item),
            Command::UseProfile(profile) => settings.use_profile(profile),
            Command::DeleteProfile(profile) => settings.delete_profile(profile),
        }
        self.search.clear();
        self.page = None;
        self.row = self.row.min(self.rows(settings).len() - 1);
        Action::Stay
    }

    /// While typing, Enter keeps the text and Esc drops it. A character that
    /// would not fit where the text is shown is refused.
    fn type_text(&mut self, input: Input, settings: &mut Settings) -> Action {
        let Row::Edit(field) = self.selected(settings) else {
            return Action::Stay;
        };
        let Some(text) = &mut self.editing else {
            return Action::Stay;
        };
        match input {
            Input::Enter if field == Field::ImportTheme => {
                return Action::ImportTheme(self.editing.take().unwrap_or_default());
            }
            Input::Enter if matches!(field, Field::ThemeColor(_) | Field::ThemeAlpha) => {
                return self.keep_theme(field);
            }
            Input::Char(ch) if accepts(field, text, ch) => text.push(ch),
            Input::Backspace => {
                text.pop();
            }
            Input::Enter if keep(field, text, settings) => self.editing = None,
            Input::Escape => self.editing = None,
            _ => {}
        }
        Action::Stay
    }

    /// A typed theme value that fits goes to the app to save; one that does
    /// not keeps typing going, and the same value changes nothing.
    fn keep_theme(&mut self, field: Field) -> Action {
        let text = self.editing.as_deref().unwrap_or_default();
        let Some(theme) = edited_theme(field, text, &self.theme) else {
            return Action::Stay;
        };
        self.editing = None;
        if theme == self.theme {
            return Action::Stay;
        }
        self.theme = theme.clone();
        Action::SaveTheme(theme)
    }

    /// The selection follows the moved row.
    fn move_row(&mut self, up: bool, settings: &mut Settings) {
        if self.page.is_some() {
            return;
        }
        let moved = match self.selected(settings) {
            Row::Open(Target::Block(block)) => Target::Block(settings.move_block(block, up)),
            Row::Open(Target::Item(block, item)) => {
                Target::Item(block, settings.move_item(block, item, up))
            }
            _ => return,
        };
        let rows = self.rows(settings);
        if let Some(index) = rows.iter().position(|row| *row == Row::Open(moved)) {
            self.row = index;
        }
    }

    fn click(
        &mut self,
        column: u16,
        row: u16,
        settings: &mut Settings,
        snapshot: &Snapshot,
        texts: &Texts,
    ) -> Action {
        if row == 0 {
            if let Some(tab) = tab_spans(texts).iter().position(|s| s.contains(&column)) {
                self.select_tab(tab);
            }
            return Action::Stay;
        }
        match self.row_at(row, settings) {
            Some(index) if index == self.position() => {
                return self.activate(settings, snapshot, texts);
            }
            Some(index) => *self.cursor() = index,
            None => {}
        }
        Action::Stay
    }

    /// The list or page row drawn at screen row `row`, if any.
    fn row_at(&self, row: u16, settings: &Settings) -> Option<usize> {
        row.checked_sub(ROWS_TOP)
            .filter(|shown| *shown < MAX_ROWS)
            .map(|shown| self.first_shown() + usize::from(shown))
            .filter(|index| *index < self.rows(settings).len())
    }

    /// In a page, the path to what it sets, and in a [ + ] list what is
    /// searched.
    fn subtitle(&self, settings: &Settings, texts: &Texts) -> String {
        let layout = &settings.layout;
        match self.page.map(|page| page.target) {
            None => texts
                .get(&format!("{}.subtitle", TABS[self.tab].key()))
                .to_string(),
            Some(Target::Block(block)) => block_label(layout, block, texts),
            Some(Target::Item(block, item)) => format!(
                "{} / {}",
                block_label(layout, block, texts),
                item_name(item_of(layout, block, item), texts)
            ),
            Some(Target::Add(block)) if self.search.is_empty() => {
                format!("{} / [ + ]", block_label(layout, block, texts))
            }
            Some(Target::Add(block)) => format!(
                "{} / [ + ]   {}",
                block_label(layout, block, texts),
                texts.get("menu.search").replace("{text}", &self.search)
            ),
            Some(Target::Profile(profile)) => profile_name(settings, profile, texts),
            Some(Target::Personalization) => texts.get("setting.personalization").to_string(),
            Some(Target::ThemeColors) => format!(
                "{} / {}",
                texts.get("setting.personalization"),
                texts.get("setting.edit_theme")
            ),
        }
    }

    fn footer_key(&self) -> &'static str {
        match (&self.editing, self.page, TABS[self.tab]) {
            (Some(_), ..) => "menu.footer.edit",
            _ if self.choosing.is_some() => "menu.footer.choose",
            (None, Some(page), _) if matches!(page.target, Target::Add(_)) => "menu.footer.add",
            (None, Some(_), _) => "menu.footer.page",
            (None, None, Tab::Stats) => "menu.footer.stats",
            (None, None, Tab::Profiles) => "menu.footer.profiles",
            (None, None, Tab::General) => "menu.footer",
            (None, None, Tab::Info) => "menu.footer.info",
        }
    }

    /// In a [ + ] list, a typed character narrows the list to the metrics
    /// whose name or component holds the text so far, ignoring case and
    /// accents (user request, 2026-12-14). One that would leave nothing is
    /// refused, so the list is never empty. Returns whether `input` was used
    /// up.
    fn search(&mut self, input: Input, settings: &Settings, texts: &Texts) -> bool {
        let Some(Page {
            target: Target::Add(block),
            ..
        }) = self.page
        else {
            return false;
        };
        let mut text = self.search.clone();
        match input {
            Input::Char(ch) => text.push(ch),
            Input::Backspace => {
                text.pop();
            }
            Input::Escape if !text.is_empty() => text.clear(),
            _ => return false,
        }
        let wanted = folded(&text);
        let layout = &settings.layout;
        let found: Vec<(Component, Metric)> = layout
            .addable(block)
            .iter()
            .filter(|item| {
                let shown =
                    item_name(item, texts) + " " + &component_label(item.component, layout, texts);
                folded(&shown).contains(&wanted)
            })
            .map(|item| (item.component, item.metric))
            .collect();
        if !found.is_empty() {
            (self.search, self.found) = (text, found);
            *self.cursor() = 0;
        }
        true
    }
}

/// Lowercase without the accents of Portuguese, so "memoria" finds
/// "Memória".
fn folded(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|ch| match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            ch => ch,
        })
        .collect()
}

/// The first three profiles go by their name in the user's language until
/// renamed.
fn profile_name(settings: &Settings, profile: usize, texts: &Texts) -> String {
    let key = match &settings.profiles[profile].name {
        ProfileName::Custom(name) => return name.clone(),
        ProfileName::Compact => "profile.compact",
        ProfileName::Detailed => "profile.detailed",
        ProfileName::Complete => "profile.complete",
    };
    texts.get(key).to_string()
}

/// The settings of a block or metric, ending with its Delete, the metrics a
/// category can add, or what a profile offers. A setting with a single choice
/// for the metric is left out; the frames block has no title, and a category
/// only its name.
fn page_rows(target: Target, settings: &Settings) -> Vec<Row> {
    let layout = &settings.layout;
    let (mut rows, delete) = match target {
        Target::Personalization => {
            return vec![
                Row::Setting(Setting::Theme),
                Row::Open(Target::ThemeColors),
                Row::Edit(Field::ImportTheme),
                Row::Do(Command::ExportTheme),
                Row::Setting(Setting::Font),
            ];
        }
        Target::ThemeColors => return theme_rows(),
        Target::Profile(profile) => (
            vec![
                Row::Do(Command::UseProfile(profile)),
                Row::Edit(Field::ProfileName(profile)),
            ],
            Command::DeleteProfile(profile),
        ),
        Target::Add(block) => {
            let count = layout.addable(block).len();
            return (0..count)
                .map(|i| Row::Do(Command::Add(block, i)))
                .collect();
        }
        Target::Block(block) => (block_rows(layout, block), Command::DeleteBlock(block)),
        Target::Item(block, item) => (
            item_rows(layout, block, item),
            Command::DeleteItem(block, item),
        ),
    };
    rows.push(Row::Do(delete));
    rows
}

/// The background, its opacity, the other colors as a theme file names
/// them, and Reset.
fn theme_rows() -> Vec<Row> {
    let colors = (1..COLOR_NAMES.len()).map(|index| Row::Edit(Field::ThemeColor(index)));
    [
        Row::Edit(Field::ThemeColor(0)),
        Row::Edit(Field::ThemeAlpha),
    ]
    .into_iter()
    .chain(colors)
    .chain([Row::Do(Command::ResetTheme)])
    .collect()
}

/// The page Esc goes back to: the colors return to Personalization, on
/// their own row; every other page to its tab.
fn parent(page: Page, settings: &Settings) -> Option<Page> {
    let back = match page.target {
        Target::ThemeColors => Target::Personalization,
        _ => return None,
    };
    let rows = page_rows(back, settings);
    let row = rows.iter().position(|row| *row == Row::Open(page.target));
    Some(Page {
        target: back,
        row: row.unwrap_or_default(),
        top: 0,
    })
}

/// The theme with the typed value; `None` for a color that is not whole or
/// an opacity over 255.
fn edited_theme(field: Field, text: &str, theme: &Theme) -> Option<Theme> {
    let mut theme = theme.clone();
    match field {
        Field::ThemeColor(index) => theme.set_color(index, Rgb::from_hex(text)?),
        Field::ThemeAlpha => theme.background_alpha = text.parse().ok()?,
        _ => return None,
    }
    Some(theme)
}

fn block_rows(layout: &Layout, block: usize) -> Vec<Row> {
    match layout.blocks[block].component {
        Some(component) if component.kind == Kind::Frames => Vec::new(),
        Some(_) => vec![
            Row::Setting(Setting::Title { block }),
            Row::Edit(Field::Title(block)),
        ],
        None => vec![Row::Edit(Field::Title(block))],
    }
}

fn item_rows(layout: &Layout, block: usize, item: usize) -> Vec<Row> {
    let metric = layout.blocks[block].items[item].metric;
    let offered = [
        (true, Row::Setting(Setting::Shown { block, item })),
        (
            display::graphs(metric).len() > 1,
            Row::Setting(Setting::Graph { block, item }),
        ),
        (
            display::sizes(metric).len() > 1,
            Row::Setting(Setting::Size { block, item }),
        ),
        (true, Row::Setting(Setting::Color { block, item })),
        (true, Row::Edit(Field::Color(block, item))),
        (
            display::takes_label(metric),
            Row::Edit(Field::Label(block, item)),
        ),
    ];
    offered
        .into_iter()
        .filter_map(|(offer, row)| offer.then_some(row))
        .collect()
}

/// Whether the metric of a list row can be read here; other rows always can.
fn support(row: Row, layout: &Layout, snapshot: &Snapshot) -> Support {
    match row {
        Row::Open(Target::Item(block, item)) => {
            let item = item_of(layout, block, item);
            snapshot.support(item.component, item.metric)
        }
        _ => Support::Yes,
    }
}

fn field_text(field: Field, settings: &Settings, theme: &Theme) -> String {
    let layout = &settings.layout;
    match field {
        Field::Label(block, item) => item_of(layout, block, item)
            .label
            .clone()
            .unwrap_or_default(),
        Field::Title(block) => layout.blocks[block].custom_title.clone(),
        Field::Color(block, item) => item_of(layout, block, item)
            .color
            .map(Rgb::hex)
            .unwrap_or_default(),
        Field::ProfileName(profile) => match &settings.profiles[profile].name {
            ProfileName::Custom(name) => name.clone(),
            _ => String::new(),
        },
        Field::NewCategory | Field::NewProfile | Field::ImportTheme => String::new(),
        Field::ThemeColor(index) => theme.color(index).hex(),
        Field::ThemeAlpha => theme.background_alpha.to_string(),
    }
}

/// A label must fit the overlay's label column; a title gets its own row, so
/// it may take the overlay's whole width.
fn max_width(field: Field) -> u16 {
    match field {
        Field::Label(..) => LABEL_MAX,
        Field::Title(_) | Field::NewCategory => OVERLAY_WIDTH,
        Field::Color(..) | Field::ThemeColor(_) => HEX_WIDTH,
        Field::ThemeAlpha => ALPHA_WIDTH,
        Field::ProfileName(_) | Field::NewProfile => LABEL_WIDTH,
        Field::ImportTheme => IMPORT_MAX,
    }
}

/// "#RRGGBB".
const HEX_WIDTH: u16 = 7;

/// "255".
const ALPHA_WIDTH: u16 = 3;

/// Room for a long path or link; the row shows its end.
const IMPORT_MAX: u16 = 1024;

/// A character that would not fit where the text is shown is refused, and so
/// is one a color cannot hold: a color takes hex digits after an optional '#',
/// and an opacity only digits.
fn accepts(field: Field, text: &str, ch: char) -> bool {
    let hex = ch.is_ascii_hexdigit() || (ch == '#' && text.is_empty());
    let allowed = match field {
        Field::Color(..) | Field::ThemeColor(_) => hex,
        Field::ThemeAlpha => ch.is_ascii_digit(),
        _ => true,
    };
    allowed && width(&format!("{text}{ch}")) <= max_width(field)
}

/// Saves the typed text. A color that is neither empty nor whole is not
/// saved, so typing goes on.
fn keep(field: Field, text: &str, settings: &mut Settings) -> bool {
    match field {
        Field::Label(block, item) => settings.set_label(block, item, text),
        Field::Title(block) => settings.set_custom_title(block, text),
        Field::Color(block, item) => return settings.set_color(block, item, text),
        Field::NewCategory => {
            settings.add_category(text);
        }
        Field::ProfileName(profile) => settings.rename_profile(profile, text),
        Field::NewProfile => {
            settings.add_profile(text);
        }
        // Handed to the app, see `type_text`.
        Field::ImportTheme | Field::ThemeColor(_) | Field::ThemeAlpha => {}
    }
    true
}

fn item_of(layout: &Layout, block: usize, item: usize) -> &Item {
    &layout.blocks[block].items[item]
}

/// Columns of each tab label with its brackets, right-aligned in the title row.
fn tab_spans(texts: &Texts) -> Vec<Range<u16>> {
    let widths: Vec<u16> = TABS
        .iter()
        .map(|tab| width(texts.get(tab.key())) + 2)
        .collect();
    let total = widths.iter().sum::<u16>() + TAB_GAP * (widths.len() as u16 - 1);
    let mut start = WIDTH - 1 - total;
    widths
        .into_iter()
        .map(|w| {
            let span = start..start + w;
            start += w + TAB_GAP;
            span
        })
        .collect()
}

/// Metrics are indented under their block's header.
fn label(row: Row, settings: &Settings, texts: &Texts) -> String {
    let layout = &settings.layout;
    let key = match row {
        Row::Open(Target::Block(block)) => return block_label(layout, block, texts),
        Row::Open(Target::Item(block, item)) => {
            return format!("  {}", item_name(item_of(layout, block, item), texts));
        }
        Row::Open(Target::Add(_)) => return "  [ + ]".to_string(),
        Row::Copy(info) => return info_label(info, layout, texts),
        Row::Open(Target::Profile(profile)) => return profile_name(settings, profile, texts),
        Row::Edit(Field::NewCategory | Field::NewProfile) => return "[ + ]".to_string(),
        Row::Edit(Field::ImportTheme) => "setting.import_theme".to_string(),
        Row::Do(Command::Add(block, index)) => {
            return item_name(&layout.addable(block)[index], texts);
        }
        Row::Do(Command::UseProfile(_)) => "page.use_profile".to_string(),
        Row::Open(Target::Personalization) => "setting.personalization".to_string(),
        Row::Open(Target::ThemeColors) => "setting.edit_theme".to_string(),
        Row::Do(Command::ExportTheme) => "setting.export_theme".to_string(),
        Row::Do(Command::ResetTheme) => "setting.reset_theme".to_string(),
        Row::Edit(Field::ThemeColor(index)) => format!("theme.field.{}", COLOR_NAMES[index]),
        Row::Edit(Field::ThemeAlpha) => "theme.field.background_alpha".to_string(),
        Row::Do(_) => "page.delete".to_string(),
        Row::Edit(Field::ProfileName(_)) => "page.name".to_string(),
        Row::Setting(setting) => setting_key(setting).to_string(),
        Row::Edit(Field::Label(..)) => "page.label".to_string(),
        Row::Edit(Field::Title(block)) if layout.blocks[block].component.is_none() => {
            "page.name".to_string()
        }
        Row::Edit(Field::Title(_)) => "page.custom_title".to_string(),
        Row::Edit(Field::Color(..)) => "page.hex_color".to_string(),
    };
    texts.get(&key).to_string()
}

fn setting_key(setting: Setting) -> &'static str {
    match setting {
        Setting::Language => "setting.language",
        Setting::UpdateInterval => "setting.update_interval",
        Setting::WindowOpacity => "setting.window_opacity",
        Setting::TextOpacity => "setting.text_opacity",
        Setting::GraphOpacity => "setting.graph_opacity",
        Setting::OverlayScale => "setting.overlay_scale",
        Setting::MenuScale => "setting.menu_scale",
        Setting::MenuKey => "setting.menu_key",
        Setting::HideKey => "setting.hide_key",
        Setting::Anchor => "setting.anchor",
        Setting::Theme => "setting.theme",
        Setting::Font => "setting.font",
        Setting::Lows => "setting.lows",
        Setting::Shown { .. } => "page.shown",
        Setting::Graph { .. } => "page.graph",
        Setting::Size { .. } => "page.size",
        Setting::Color { .. } => "page.color",
        Setting::Title { .. } => "page.title",
    }
}

/// Whether a click at `column` hits the `<` (false: step back) or the `>`
/// (true) of `"< {shown} >"` drawn at `VALUE_X`.
fn arrow_at(column: u16, shown: &str) -> Option<bool> {
    match column.checked_sub(VALUE_X)? {
        0 => Some(false),
        offset if offset == width(shown) + 3 => Some(true),
        _ => None,
    }
}

/// A category shows the name it was given.
fn block_label(layout: &Layout, block: usize, texts: &Texts) -> String {
    match layout.blocks[block].component {
        Some(component) => component_label(component, layout, texts),
        None => layout.blocks[block].custom_title.clone(),
    }
}

/// Numbered from 1 when several components of the kind were found, as the
/// overlay's short titles are. A bridged sensor names the device its
/// source puts it under.
fn component_label(component: Component, layout: &Layout, texts: &Texts) -> String {
    if component.kind == Kind::Bridge {
        let entry = layout.bridge.get(usize::from(component.index));
        return entry.map_or_else(String::new, |entry| entry.group.clone());
    }
    let name = texts
        .get(&format!("block.{}", kind_key(component.kind)))
        .to_string();
    let several = layout
        .detected
        .iter()
        .any(|c| c.kind == component.kind && *c != component);
    match several {
        true => format!("{name}{}", component.index + 1),
        false => name,
    }
}

/// An item's name in the menu. A bridged sensor has no text of ours: it
/// goes by the label its source gave.
fn item_name(item: &Item, texts: &Texts) -> String {
    match (&item.label, item.component.kind) {
        (Some(label), Kind::Bridge) => label.clone(),
        _ => texts.get(&item_key(item)).to_string(),
    }
}

/// A metric's name as the Statistics tab gives it, for a reading that is
/// not in the layout.
fn metric_name(component: Component, metric: Metric, texts: &Texts) -> String {
    item_name(&Item::new(component, metric, Graph::None), texts)
}

/// An item's label names its component too, since a metric such as usage
/// repeats in every block.
fn item_key(item: &Item) -> String {
    format!(
        "item.{}.{}",
        kind_key(item.component.kind),
        metric_key(item.metric)
    )
}

fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Frames => "frames",
        Kind::Cpu => "cpu",
        Kind::Gpu => "gpu",
        Kind::Memory => "memory",
        Kind::Disk => "disk",
        Kind::Network => "network",
        Kind::Kernel => "kernel",
        Kind::Board => "board",
        Kind::Windows => "windows",
        Kind::Battery => "battery",
        Kind::Bridge => "bridge",
        Kind::Program => "program",
        Kind::Spectrack => "spectrack",
    }
}

fn metric_key(metric: Metric) -> &'static str {
    match metric {
        Metric::Fps => "fps",
        Metric::FrameGeneration => "frame_generation",
        Metric::FrameTime => "frame_time",
        Metric::Low1 => "low_1",
        Metric::Low01 => "low_01",
        Metric::DisplayLatency => "display_latency",
        Metric::ClickLatency => "click_latency",
        Metric::PcLatency => "pc_latency",
        Metric::GpuBusy => "gpu_busy",
        Metric::PresentMode => "present_mode",
        Metric::DroppedFrames => "dropped_frames",
        Metric::Usage => "usage",
        Metric::Temperature => "temperature",
        Metric::Memory => "memory",
        Metric::ThreadUsage => "thread_usage",
        Metric::Executable => "executable",
        Metric::FileVersion => "file_version",
        Metric::GraphicsApi => "graphics_api",
        Metric::MemoryControllerUsage => "memory_controller_usage",
        Metric::EncoderUsage => "encoder_usage",
        Metric::DecoderUsage => "decoder_usage",
        Metric::BusUsage => "bus_usage",
        Metric::BusThroughput => "bus_throughput",
        Metric::CoreClock => "core_clock",
        Metric::MemoryClock => "memory_clock",
        Metric::Power => "power",
        Metric::PowerLimit => "power_limit",
        Metric::FanSpeed => "fan_speed",
        Metric::FanRpm => "fan_rpm",
        Metric::Limiters => "limiters",
        Metric::PcieLink => "pcie_link",
        Metric::PcieReplays => "pcie_replays",
        Metric::EccErrors => "ecc_errors",
        Metric::Hotspot => "hotspot",
        Metric::MemoryJunction => "memory_junction",
        Metric::CoreVoltage => "core_voltage",
        Metric::Ppt => "ppt",
        Metric::Tdc => "tdc",
        Metric::Edc => "edc",
        Metric::FabricClock => "fabric_clock",
        Metric::UncoreClock => "uncore_clock",
        Metric::Engine3d => "engine_3d",
        Metric::EngineCompute => "engine_compute",
        Metric::EngineCopy => "engine_copy",
        Metric::EngineDecode => "engine_decode",
        Metric::EngineEncode => "engine_encode",
        Metric::GameEngine3d => "game_engine_3d",
        Metric::GameEngineCompute => "game_engine_compute",
        Metric::GameEngineCopy => "game_engine_copy",
        Metric::GameEngineDecode => "game_engine_decode",
        Metric::GameEngineEncode => "game_engine_encode",
        Metric::GameSharedMemory => "game_shared_memory",
        Metric::CcdTemperature => "ccd_temperature",
        Metric::CommitCharge => "commit_charge",
        Metric::GameMemory => "game_memory",
        Metric::GameHardFaults => "game_hard_faults",
        Metric::GameDiskRead => "game_read",
        Metric::GameDiskWrite => "game_write",
        Metric::DiskResponse => "response",
        Metric::GameSent => "game_sent",
        Metric::GameReceived => "game_received",
        Metric::Ping => "ping",
        Metric::Jitter => "jitter",
        Metric::PacketLoss => "packet_loss",
        Metric::DpcLatency => "dpc_latency",
        Metric::DpcDriver => "dpc_driver",
        Metric::IsrLatency => "isr_latency",
        Metric::IsrDriver => "isr_driver",
        Metric::BoardTemperatures => "board_temperatures",
        Metric::DimmTemperatures => "dimm_temperatures",
        Metric::ContextSwitches => "context_switches",
        Metric::ProcessorQueue => "processor_queue",
        Metric::DpcTime => "dpc_time",
        Metric::InterruptTime => "interrupt_time",
        Metric::PagingRate => "paging_rate",
        Metric::StandbyMemory => "standby_memory",
        Metric::Battery => "battery",
        Metric::Bridge => "value",
    }
}

fn description_key(row: Row, layout: &Layout, snapshot: &Snapshot) -> &'static str {
    match row {
        Row::Setting(setting) => setting_description_key(setting),
        Row::Edit(Field::Label(..)) => "description.label",
        Row::Edit(Field::Title(block)) if layout.blocks[block].component.is_none() => {
            "description.name"
        }
        Row::Edit(Field::Title(_)) => "description.custom_title",
        Row::Edit(Field::Color(..)) => "description.hex_color",
        Row::Edit(Field::NewCategory) => "description.new_category",
        Row::Edit(Field::ProfileName(_)) => "description.profile_name",
        Row::Edit(Field::NewProfile) => "description.new_profile",
        Row::Edit(Field::ImportTheme) => "description.import_theme",
        Row::Open(Target::Add(_)) => "description.add_metric",
        Row::Copy(Info::All) => "description.copy_all",
        Row::Copy(_) => "description.copy_line",
        Row::Open(Target::Profile(_)) => "description.profile",
        Row::Do(Command::Add(..)) => "description.pick",
        Row::Do(Command::UseProfile(_)) => "description.use_profile",
        Row::Do(Command::DeleteProfile(_)) => "description.delete_profile",
        Row::Open(Target::Personalization) => "description.personalization",
        Row::Open(Target::ThemeColors) => "description.edit_theme",
        Row::Do(Command::ExportTheme) => "description.export_theme",
        Row::Do(Command::ResetTheme) => "description.reset_theme",
        Row::Edit(Field::ThemeColor(_)) => "description.theme_color",
        Row::Edit(Field::ThemeAlpha) => "description.theme_alpha",
        Row::Do(_) => "description.delete",
        Row::Open(Target::Block(block)) => match layout.blocks[block].component {
            Some(component) if component.kind == Kind::Frames => "description.frames",
            Some(_) => "description.block",
            None => "description.category",
        },
        Row::Open(Target::Item(..)) => match support(row, layout, snapshot) {
            Support::Yes => "description.item",
            Support::Unsupported => "support.unsupported.description",
            Support::NeedsAdmin => "support.needs_admin.description",
            Support::NeedsPawnIo => "support.needs_pawnio.description",
        },
    }
}

fn setting_description_key(setting: Setting) -> &'static str {
    match setting {
        Setting::Language => "setting.language.description",
        Setting::UpdateInterval => "setting.update_interval.description",
        Setting::WindowOpacity => "setting.window_opacity.description",
        Setting::TextOpacity => "setting.text_opacity.description",
        Setting::GraphOpacity => "setting.graph_opacity.description",
        Setting::OverlayScale => "setting.overlay_scale.description",
        Setting::MenuScale => "setting.menu_scale.description",
        Setting::MenuKey => "setting.menu_key.description",
        Setting::HideKey => "setting.hide_key.description",
        Setting::Anchor => "setting.anchor.description",
        Setting::Theme => "setting.theme.description",
        Setting::Font => "setting.font.description",
        Setting::Lows => "setting.lows.description",
        Setting::Shown { .. } => "setting.section.description",
        Setting::Graph { .. } => "description.graph",
        Setting::Size { .. } => "description.size",
        Setting::Color { .. } => "description.color",
        Setting::Title { .. } => "description.title",
    }
}

fn value(
    row: Row,
    settings: &Settings,
    snapshot: &Snapshot,
    theme: &Theme,
    texts: &Texts,
) -> String {
    let layout = &settings.layout;
    match row {
        Row::Setting(setting) => setting_value(setting, settings, texts),
        Row::Open(Target::Block(block)) => block_value(block, layout, snapshot, texts),
        Row::Open(Target::Item(block, item)) => match support(row, layout, snapshot) {
            Support::Yes => on_off(item_of(layout, block, item).shown, texts),
            Support::Unsupported => texts.get("support.unsupported").to_string(),
            Support::NeedsAdmin => texts.get("support.needs_admin").to_string(),
            Support::NeedsPawnIo => texts.get("support.needs_pawnio").to_string(),
        },
        Row::Edit(Field::Label(block, item)) => match &item_of(layout, block, item).label {
            Some(label) => label.clone(),
            None => texts.get("value.default").to_string(),
        },
        Row::Edit(Field::Title(block)) => layout.blocks[block].custom_title.clone(),
        Row::Edit(Field::Color(block, item)) => match item_of(layout, block, item).color {
            Some(rgb) => rgb.hex(),
            None => color_value(None, texts),
        },
        Row::Open(Target::Add(_)) => texts.get("menu.add_metric").to_string(),
        Row::Copy(info) => info_value(info, snapshot),
        Row::Edit(Field::NewCategory) => texts.get("menu.new_category").to_string(),
        Row::Edit(Field::NewProfile) => texts.get("menu.new_profile").to_string(),
        Row::Edit(Field::ImportTheme) => texts.get("value.import_theme").to_string(),
        Row::Edit(Field::ProfileName(profile)) => profile_name(settings, profile, texts),
        Row::Do(Command::Add(block, index)) => {
            component_label(layout.addable(block)[index].component, layout, texts)
        }
        Row::Open(Target::Profile(profile)) | Row::Do(Command::UseProfile(profile))
            if settings.profile == Some(profile) =>
        {
            texts.get("value.in_use").to_string()
        }
        Row::Open(Target::Personalization) => setting_value(Setting::Theme, settings, texts),
        Row::Edit(Field::ThemeColor(index)) => theme.color(index).hex(),
        Row::Edit(Field::ThemeAlpha) => theme.background_alpha.to_string(),
        Row::Do(Command::ExportTheme) => texts.get("value.export_theme").to_string(),
        Row::Open(Target::Profile(_) | Target::ThemeColors) | Row::Do(_) => String::new(),
    }
}

/// A block shows its title as the overlay draws it.
fn block_value(block: usize, layout: &Layout, snapshot: &Snapshot, texts: &Texts) -> String {
    let block = &layout.blocks[block];
    if block.component.is_some_and(|c| c.kind == Kind::Frames) {
        return String::new();
    }
    let title = overlay::title(block, snapshot, texts);
    if title.is_empty() {
        texts.get("title.hidden").to_string()
    } else {
        title
    }
}

/// Font names are not translated.
fn font_value(font: &FontChoice) -> String {
    match font {
        FontChoice::TerminusBold => "Terminus Bold".to_string(),
        FontChoice::TerminusNormal => "Terminus".to_string(),
        FontChoice::Installed(name) => name.clone(),
    }
}

fn setting_value(setting: Setting, settings: &Settings, texts: &Texts) -> String {
    let layout = &settings.layout;
    let key = match setting {
        Setting::Language => return language_value(settings, texts),
        Setting::UpdateInterval => return format!("{} ms", settings.update_interval_ms),
        Setting::WindowOpacity => match settings.window_opacity {
            Some(percent) => return format!("{percent}%"),
            None => "value.theme".to_string(),
        },
        Setting::TextOpacity => return format!("{}%", settings.text_opacity),
        Setting::GraphOpacity => return format!("{}%", settings.graph_opacity),
        Setting::OverlayScale => return format!("{}%", settings.overlay_scale),
        Setting::MenuScale => return format!("{}%", settings.menu_scale),
        Setting::MenuKey => return settings.menu_key.name(),
        Setting::HideKey => return settings.hide_key.name(),
        Setting::Anchor => match settings.anchor {
            Anchor::Window => "value.window".to_string(),
            Anchor::Monitor => "value.monitor".to_string(),
        },
        Setting::Lows => match settings.lows {
            Lows::Percentile => "lows.percentile".to_string(),
            Lows::AverageOfWorst => "lows.average_of_worst".to_string(),
        },
        Setting::Theme => match &settings.theme {
            Some(name) => return name.clone(),
            None => "value.built_in_theme".to_string(),
        },
        Setting::Font => return font_value(&settings.font),
        Setting::Shown { block, item } => return on_off(item_of(layout, block, item).shown, texts),
        Setting::Graph { block, item } => graph_key(item_of(layout, block, item).graph),
        Setting::Size { block, item } => size_key(item_of(layout, block, item).size),
        Setting::Color { block, item } => {
            return color_value(item_of(layout, block, item).color, texts);
        }
        Setting::Title { block } => title_key(layout.blocks[block].title),
    };
    texts.get(&key).to_string()
}

fn language_value(settings: &Settings, texts: &Texts) -> String {
    let key = match settings.language {
        Some(language) => format!("language.{}", language.code()),
        None => "value.auto".to_string(),
    };
    texts.get(&key).to_string()
}

fn on_off(on: bool, texts: &Texts) -> String {
    texts
        .get(if on { "value.on" } else { "value.off" })
        .to_string()
}

fn graph_key(graph: Graph) -> String {
    let name = match graph {
        Graph::None => "none",
        Graph::UsageLine => "usage_line",
        Graph::UsageFill => "usage_fill",
        Graph::Bars => "bars",
        Graph::Line => "line",
        Graph::StackedBars => "stacked_bars",
    };
    format!("graph.{name}")
}

fn size_key(size: Size) -> String {
    let name = match size {
        Size::Normal => "normal",
        Size::Large => "large",
    };
    format!("size.{name}")
}

/// A color of `COLORS` by its name and a typed one by its hex; `None` is the
/// theme's color.
fn color_value(rgb: Option<Rgb>, texts: &Texts) -> String {
    let Some(rgb) = rgb else {
        return texts.get("color.theme").to_string();
    };
    match COLORS.iter().find(|(_, c)| *c == rgb) {
        Some((name, _)) => texts.get(&format!("color.{name}")).to_string(),
        None => rgb.hex(),
    }
}

fn title_key(title: Title) -> String {
    let name = match title {
        Title::Short => "short",
        Title::Name => "name",
        Title::Custom => "custom",
        Title::Hidden => "hidden",
    };
    format!("title.{name}")
}

fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

/// The end of `text` that fits `columns`, where the typing is.
fn tail(text: &str, columns: u16) -> &str {
    let mut used = 0;
    for (at, ch) in text.char_indices().rev() {
        used += ch.width().unwrap_or(0);
        if used > usize::from(columns) {
            return &text[at + ch.len_utf8()..];
        }
    }
    text
}

fn put(buffer: &mut Buffer, x: u16, y: u16, text: &str, rgb: Rgb) {
    buffer.set_string(x, y, text, Style::new().fg(color(rgb)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectrack_core::bridge::BridgeSensor;
    use spectrack_core::i18n::Language;
    use spectrack_core::reading::{Component, Reading, Value};

    fn texts() -> Texts {
        Texts::load(Language::En)
    }

    /// Every metric of the default layout readable, with no values.
    fn readable() -> Snapshot {
        let readings = Layout::default()
            .blocks
            .iter()
            .flat_map(|block| {
                block.items.iter().map(|item| Reading {
                    component: item.component,
                    metric: item.metric,
                    support: Support::Yes,
                    value: None,
                    history: Vec::new(),
                })
            })
            .collect();
        Snapshot {
            names: Vec::new(),
            readings,
        }
    }

    fn press_with(
        menu: &mut Menu,
        settings: &mut Settings,
        snapshot: &Snapshot,
        inputs: &[Input],
    ) -> Action {
        let texts = texts();
        let mut action = Action::Stay;
        for input in inputs {
            action = menu.handle(*input, settings, snapshot, &texts);
        }
        action
    }

    fn press(menu: &mut Menu, settings: &mut Settings, inputs: &[Input]) -> Action {
        press_with(menu, settings, &readable(), inputs)
    }

    fn typed(text: &str) -> Vec<Input> {
        text.chars().map(Input::Char).collect()
    }

    fn screen_of(menu: &Menu, settings: &Settings, snapshot: &Snapshot) -> Screen {
        menu.screen(settings, snapshot, &Theme::default(), &texts())
    }

    fn row(screen: &Screen, y: u16) -> String {
        (0..screen.buffer.area.width)
            .map(|x| screen.buffer[(x, y)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn labels(screen: &Screen, count: u16) -> Vec<String> {
        (0..count)
            .map(|y| {
                let text = row(screen, ROWS_TOP + y);
                text.get(LABEL_X.into()..VALUE_X.into())
                    .unwrap_or(&text[LABEL_X.into()..])
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    const CPU_USAGE_ROW: usize = 14;

    #[test]
    fn rows_and_tabs_stop_at_the_ends() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Up]);
        assert_eq!((menu.tab, menu.row), (0, 0));
        press(&mut menu, &mut settings, &[Input::Down; 15]);
        assert_eq!((menu.tab, menu.row), (0, 11));
        press(&mut menu, &mut settings, &[Input::Left]);
        assert_eq!((menu.tab, menu.row), (0, 11));
        press(&mut menu, &mut settings, &[Input::Right; 4]);
        assert_eq!((menu.tab, menu.row), (3, 0));
        assert_eq!(settings, Settings::default());
    }

    /// The GPU named, the program's executable read, and one CPU sensor
    /// that needs PawnIO beside the readable ones.
    fn info_snapshot() -> Snapshot {
        let mut snapshot = readable();
        let gpu = Component::first(Kind::Gpu);
        snapshot.names.push((gpu, "GeForce RTX 4070 SUPER".into()));
        let mut set = |kind, metric, support, value| {
            let component = Component::first(kind);
            let reading = snapshot
                .readings
                .iter_mut()
                .find(|r| r.component == component && r.metric == metric)
                .expect("in the default layout");
            (reading.support, reading.value) = (support, value);
        };
        let executable = Some(Value::Text("game.exe".into()));
        set(Kind::Program, Metric::Executable, Support::Yes, executable);
        set(
            Kind::Cpu,
            Metric::CcdTemperature,
            Support::NeedsPawnIo,
            None,
        );
        snapshot
    }

    #[test]
    fn the_info_tab_shows_the_system_and_the_program_in_focus() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let snapshot = info_snapshot();
        press_with(&mut menu, &mut settings, &snapshot, &[Input::Right; 3]);
        let screen = screen_of(&menu, &settings, &snapshot);
        let expected = [
            "CPU",
            "GPU",
            "RAM",
            "Disk",
            "Motherboard",
            "Bluetooth battery",
            "Executable",
            "File version",
            "Graphics API",
            "Spectrack version",
            "Copy all",
        ];
        assert_eq!(labels(&screen, expected.len() as u16), expected);
        assert!(row(&screen, ROWS_TOP + 1).ends_with("GeForce RTX 4070 SUPER"));
        assert!(row(&screen, ROWS_TOP + 6).ends_with("game.exe"));
        assert!(row(&screen, ROWS_TOP + 7).ends_with('—'));
    }

    #[test]
    fn the_info_tab_copies_a_line_or_everything_with_what_was_not_read() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let snapshot = info_snapshot();
        let keys = [Input::Right, Input::Right, Input::Right, Input::Down];
        press_with(&mut menu, &mut settings, &snapshot, &keys);
        let action = press_with(&mut menu, &mut settings, &snapshot, &[Input::Enter]);
        assert_eq!(action, Action::Copy("GPU: GeForce RTX 4070 SUPER".into()));
        let keys = [Input::Down; 20];
        press_with(&mut menu, &mut settings, &snapshot, &keys);
        let Action::Copy(all) = press_with(&mut menu, &mut settings, &snapshot, &[Input::Enter])
        else {
            panic!("Copy all copies");
        };
        assert!(
            all.starts_with("CPU: —\nGPU: GeForce RTX 4070 SUPER\n"),
            "{all}"
        );
        assert!(all.contains("\nExecutable: game.exe\n"), "{all}");
        let not_read =
            "\n\nNot read\nCPU / Temperature per CCD: needs administrator and the PawnIO driver";
        assert!(all.ends_with(not_read), "{all}");
        assert!(!all.contains("CPU usage"), "{all}");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn a_general_row_anchors_the_overlay_to_the_window_or_the_monitor() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Down; 10]);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 10).starts_with("  Anchor to"));
        assert!(row(&screen, ROWS_TOP + 10).ends_with("window in focus"));
        press(
            &mut menu,
            &mut settings,
            &[Input::Enter, Input::Right, Input::Enter],
        );
        assert_eq!(settings.anchor, Anchor::Monitor);
    }

    /// General's last row, then Enter.
    const OPEN_PERSONALIZATION: [Input; 12] = {
        let mut keys = [Input::Down; 12];
        keys[11] = Input::Enter;
        keys
    };

    /// Personalization, then its Edit theme row.
    fn open_colors(menu: &mut Menu, settings: &mut Settings) {
        press(menu, settings, &OPEN_PERSONALIZATION);
        press(menu, settings, &[Input::Down, Input::Enter]);
    }

    /// Clears the typed value of the selected row and types `text`.
    fn retype(text: &str) -> Vec<Input> {
        [
            [Input::Enter].as_slice(),
            &[Input::Backspace; 7],
            &typed(text),
        ]
        .concat()
    }

    #[test]
    fn the_theme_and_font_rows_offer_the_lists_the_menu_opened_with() {
        let mut menu = Menu::new(
            vec!["Night".into()],
            vec!["Consolas".into()],
            Theme::default(),
        );
        let mut settings = Settings::default();
        press(&mut menu, &mut settings, &[Input::Down; 11]);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 11).starts_with("  Personalization"));
        press(&mut menu, &mut settings, &[Input::Enter]);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP).starts_with("  Theme"));
        assert!(row(&screen, ROWS_TOP).ends_with("built-in"));
        assert!(row(&screen, ROWS_TOP + 4).ends_with("Terminus Bold"));
        let choose = [Input::Enter, Input::Right, Input::Enter];
        press(&mut menu, &mut settings, &choose);
        assert_eq!(settings.theme.as_deref(), Some("Night"));
        press(&mut menu, &mut settings, &[Input::Down; 4]);
        press(&mut menu, &mut settings, &[Input::Enter, Input::Right]);
        press(&mut menu, &mut settings, &choose[1..]);
        assert_eq!(settings.font, FontChoice::Installed("Consolas".into()));
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 4).ends_with("Consolas"));
    }

    #[test]
    fn a_typed_theme_color_goes_to_the_app_to_save() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        open_colors(&mut menu, &mut settings);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP).starts_with("  Background"));
        let action = press(&mut menu, &mut settings, &retype("#102030"));
        assert_eq!(action, Action::Stay);
        let action = press(&mut menu, &mut settings, &[Input::Enter]);
        let theme = Theme {
            background: Rgb(0x10, 0x20, 0x30),
            ..Theme::default()
        };
        assert_eq!(action, Action::SaveTheme(theme.clone()));
        assert_eq!(menu.theme, theme);
        assert_eq!(menu.editing, None);
    }

    #[test]
    fn a_partial_color_or_an_opacity_over_255_keeps_typing() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        open_colors(&mut menu, &mut settings);
        press(&mut menu, &mut settings, &retype("#12"));
        assert_eq!(
            press(&mut menu, &mut settings, &[Input::Enter]),
            Action::Stay
        );
        assert_eq!(menu.editing.as_deref(), Some("#12"));
        press(&mut menu, &mut settings, &[Input::Escape, Input::Down]);
        press(&mut menu, &mut settings, &retype("300"));
        assert_eq!(
            press(&mut menu, &mut settings, &[Input::Enter]),
            Action::Stay
        );
        assert_eq!(menu.editing.as_deref(), Some("300"));
        let inputs = [
            [Input::Backspace; 3].as_slice(),
            &typed("100"),
            &[Input::Enter],
        ]
        .concat();
        let action = press(&mut menu, &mut settings, &inputs);
        let theme = Theme {
            background_alpha: 100,
            ..Theme::default()
        };
        assert_eq!(action, Action::SaveTheme(theme));
    }

    #[test]
    fn esc_from_the_colors_goes_back_to_personalization_on_their_row() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        open_colors(&mut menu, &mut settings);
        press(&mut menu, &mut settings, &[Input::Down, Input::Escape]);
        let page = menu.page.expect("Personalization stays open");
        assert_eq!((page.target, page.row), (Target::Personalization, 1));
        press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(menu.page, None);
    }

    #[test]
    fn reset_hands_the_default_theme_to_the_app() {
        let theme = Theme {
            cpu: Rgb(1, 2, 3),
            ..Theme::default()
        };
        let mut menu = Menu::new(Vec::new(), Vec::new(), theme);
        let mut settings = Settings::default();
        open_colors(&mut menu, &mut settings);
        press(&mut menu, &mut settings, &[Input::Down; 30]);
        let action = press(&mut menu, &mut settings, &[Input::Enter]);
        assert_eq!(action, Action::SaveTheme(Theme::default()));
        assert_eq!(menu.theme, Theme::default());
    }

    #[test]
    fn export_asks_the_app_to_copy_the_theme() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &OPEN_PERSONALIZATION);
        let action = press(
            &mut menu,
            &mut settings,
            &[Input::Down, Input::Down, Input::Down, Input::Enter],
        );
        assert_eq!(action, Action::ExportTheme);
        assert!(menu.page.is_some());
    }

    #[test]
    fn the_import_row_hands_the_typed_source_to_the_app_and_shows_its_answer() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &OPEN_PERSONALIZATION);
        press(&mut menu, &mut settings, &[Input::Down; 2]);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 2).starts_with("  Import theme"));
        let mut keys = vec![Input::Enter];
        keys.extend(
            "https://example.com/a-very-long-path/to/the/theme-file-of-the-night.json"
                .chars()
                .map(Input::Char),
        );
        press(&mut menu, &mut settings, &keys);
        // A long link shows its end, where the typing is.
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 2).ends_with("theme-file-of-the-night.json_"));
        let action = press(&mut menu, &mut settings, &[Input::Enter]);
        let link = "https://example.com/a-very-long-path/to/the/theme-file-of-the-night.json";
        assert_eq!(action, Action::ImportTheme(link.to_string()));
        menu.set_message("Theme imported.".to_string());
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, DESCRIPTION_Y + 1).starts_with(" Theme imported."));
        press(&mut menu, &mut settings, &[Input::Up]);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(!row(&screen, DESCRIPTION_Y + 1).contains("imported"));
    }

    #[test]
    fn only_a_theme_path_takes_characters_the_fonts_cannot_draw() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &OPEN_PERSONALIZATION);
        press(&mut menu, &mut settings, &[Input::Down; 2]);
        assert!(!menu.takes_any_character(&settings));
        press(&mut menu, &mut settings, &[Input::Enter]);
        assert!(menu.takes_any_character(&settings));
        press(
            &mut menu,
            &mut settings,
            &[Input::Escape, Input::Up, Input::Up, Input::Escape],
        );
        press(
            &mut menu,
            &mut settings,
            &[
                Input::Right,
                Input::Right,
                Input::Down,
                Input::Enter,
                Input::Down,
                Input::Enter,
            ],
        );
        assert!(menu.editing.is_some());
        assert!(!menu.takes_any_character(&settings));
    }

    #[test]
    fn the_profiles_tab_lists_them_and_marks_the_one_in_use() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Right; 2]);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(
            labels(&screen, 4),
            ["Compact", "Detailed", "Complete", "[ + ]"]
        );
        assert!(row(&screen, ROWS_TOP + 1).ends_with("in use"));
        assert!(!row(&screen, ROWS_TOP).ends_with("in use"));
    }

    #[test]
    fn a_profile_page_uses_renames_and_deletes_it() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let open_use = [Input::Right, Input::Right, Input::Enter, Input::Enter];
        press(&mut menu, &mut settings, &open_use);
        assert_eq!(settings.profile, Some(0));
        assert_eq!(settings.layout, Layout::compact());
        assert_eq!(menu.page, None);

        let rename = [
            [Input::Enter, Input::Down, Input::Enter].as_slice(),
            &typed("Tiny"),
            &[Input::Enter],
        ]
        .concat();
        press(&mut menu, &mut settings, &rename);
        assert_eq!(
            settings.profiles[0].name,
            ProfileName::Custom("Tiny".into())
        );
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 1).starts_with(" Tiny"));

        press(&mut menu, &mut settings, &[Input::Down, Input::Enter]);
        assert_eq!(settings.profiles.len(), 2);
        assert_eq!(settings.profile, None);
        assert_eq!(menu.page, None);
    }

    #[test]
    fn the_last_plus_makes_a_profile_of_what_is_shown() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        settings.delete_block(1);
        let inputs = [
            [Input::Right, Input::Right].as_slice(),
            &[Input::Down; 3],
            &[Input::Enter],
            &typed("Mine"),
            &[Input::Enter],
        ]
        .concat();
        press(&mut menu, &mut settings, &inputs);
        assert_eq!(settings.profiles.len(), 4);
        assert_eq!(settings.profile, Some(3));
        assert_eq!(settings.profiles[3].layout, settings.layout);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(labels(&screen, 5)[3], "Mine");
    }

    /// The [ + ] of a new category, which offers every metric.
    fn category_plus() -> (Menu, Settings, usize) {
        let mut settings = Settings::default();
        let block = settings.add_category("Temps").unwrap();
        let menu = Menu {
            tab: 1,
            page: Some(Page {
                target: Target::Add(block),
                row: 0,
                top: 0,
            }),
            ..Menu::default()
        };
        (menu, settings, block)
    }

    #[test]
    fn typing_in_a_plus_list_narrows_it_and_refuses_what_finds_nothing() {
        let (mut menu, mut settings, _) = category_plus();
        let everything = menu.rows(&settings).len();
        press(&mut menu, &mut settings, &typed("TEMP"));
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 1).contains("[ + ]   search: TEMP"));
        let found = menu.rows(&settings).len();
        assert!(found > 1 && found < everything, "{found}");
        for y in 0..found.min(MAX_ROWS.into()) as u16 {
            let shown = row(&screen, ROWS_TOP + y).to_lowercase();
            assert!(shown.contains("temp"), "{shown}");
        }
        press(&mut menu, &mut settings, &typed("q"));
        assert_eq!(menu.rows(&settings).len(), found);
        assert_eq!(menu.search, "TEMP");
    }

    #[test]
    fn a_search_takes_in_the_component_and_enter_adds_what_it_found() {
        let (mut menu, mut settings, block) = category_plus();
        // Only the component's name, after the metric's, has "cpu" here.
        press(&mut menu, &mut settings, &typed("temperature cpu"));
        let addable = settings.layout.addable(block);
        let rows = menu.rows(&settings);
        assert!(!rows.is_empty());
        for row in &rows {
            let Row::Do(Command::Add(_, index)) = row else {
                panic!("{row:?}");
            };
            assert_eq!(addable[*index].component.kind, Kind::Cpu);
        }
        press(&mut menu, &mut settings, &[Input::Enter]);
        let added = &settings.layout.blocks[block].items[0];
        assert_eq!(added.component.kind, Kind::Cpu);
    }

    #[test]
    fn esc_clears_a_search_before_going_back() {
        let (mut menu, mut settings, _) = category_plus();
        let everything = menu.rows(&settings).len();
        press(&mut menu, &mut settings, &typed("fps"));
        press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(menu.rows(&settings).len(), everything);
        assert!(menu.page.is_some());
        press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(menu.page, None);
    }

    #[test]
    fn search_ignores_case_and_accents() {
        assert_eq!(folded("Memória Ação"), "memoria acao");
    }

    #[test]
    fn enter_changes_the_selected_setting_and_esc_closes() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(
            &mut menu,
            &mut settings,
            &[Input::Down, Input::Enter, Input::Right, Input::Enter],
        );
        assert_eq!(settings.update_interval_ms, 500);
        assert_eq!(settings.language, None);
        press(
            &mut menu,
            &mut settings,
            &[
                Input::Down,
                Input::Enter,
                Input::Right,
                Input::Enter,
                Input::Down,
            ],
        );
        let twice_right = [Input::Enter, Input::Right, Input::Right, Input::Enter];
        press(&mut menu, &mut settings, &twice_right);
        assert_eq!(
            (settings.window_opacity, settings.text_opacity),
            (Some(100), 80)
        );
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 4).ends_with("100%"));
        let action = press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(action, Action::Close);
    }

    #[test]
    fn enter_opens_a_choice_that_arrows_change_and_enter_keeps() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Down, Input::Enter]);
        assert_eq!(settings.update_interval_ms, 1000);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 3).ends_with("< 1000 ms >"));
        assert!(row(&screen, FOOTER_Y).starts_with(" Left/Right choose"));
        press(&mut menu, &mut settings, &[Input::Right]);
        assert_eq!((settings.update_interval_ms, menu.tab), (500, 0));
        press(&mut menu, &mut settings, &[Input::Left, Input::Left]);
        assert_eq!(settings.update_interval_ms, 250);
        press(&mut menu, &mut settings, &[Input::Enter, Input::Down]);
        assert_eq!((settings.update_interval_ms, menu.row), (250, 2));
        assert!(row(&screen_of(&menu, &settings, &readable()), 3).ends_with(" 250 ms"));
    }

    #[test]
    fn esc_drops_the_choice_and_only_then_closes() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let inputs = [Input::Down, Input::Enter, Input::Right, Input::Escape];
        let action = press(&mut menu, &mut settings, &inputs);
        assert_eq!((action, settings.update_interval_ms), (Action::Stay, 1000));
        assert!(!row(&screen_of(&menu, &settings, &readable()), 3).contains('<'));
        assert_eq!(
            press(&mut menu, &mut settings, &[Input::Escape]),
            Action::Close
        );
    }

    #[test]
    fn clicks_on_the_arrows_step_and_elsewhere_keep_the_choice() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let click = |column| Input::Click { column, row: 3 };
        press(&mut menu, &mut settings, &[click(5), click(5)]);
        press(&mut menu, &mut settings, &[click(VALUE_X)]);
        assert_eq!(settings.update_interval_ms, 250);
        let right = VALUE_X + width("< 250 ms >") - 1;
        press(&mut menu, &mut settings, &[click(right)]);
        assert_eq!(settings.update_interval_ms, 1000);
        press(&mut menu, &mut settings, &[click(5), Input::Right]);
        assert_eq!((settings.update_interval_ms, menu.tab), (1000, 1));
    }

    #[test]
    fn the_pointer_state_changes_only_with_what_the_pointer_moved() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let hover = |row| Input::Hover { column: 5, row };
        press(&mut menu, &mut settings, &[hover(ROWS_TOP + 1)]);
        let before = menu.pointer_state();
        press(&mut menu, &mut settings, &[hover(ROWS_TOP + 1)]);
        assert!(menu.pointer_state() == before);
        press(&mut menu, &mut settings, &[hover(ROWS_TOP + 2)]);
        assert!(menu.pointer_state() != before);
        let before = menu.pointer_state();
        menu.set_message("copied".into());
        press(&mut menu, &mut settings, &[hover(ROWS_TOP + 2)]);
        assert!(menu.pointer_state() == before);
        menu.set_message("copied".into());
        assert!(menu.pointer_state() != before);
    }

    #[test]
    fn the_pointer_selects_the_row_under_it_so_one_click_acts() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let hover = |row| Input::Hover { column: 5, row };
        press(
            &mut menu,
            &mut settings,
            &[Input::Right, hover(ROWS_TOP + CPU_USAGE_ROW as u16)],
        );
        assert_eq!((menu.tab, menu.row), (1, CPU_USAGE_ROW));
        let general_tab = tab_spans(&texts())[0].start;
        press(&mut menu, &mut settings, &[hover(0)]);
        press(
            &mut menu,
            &mut settings,
            &[Input::Hover {
                column: general_tab,
                row: 0,
            }],
        );
        press(&mut menu, &mut settings, &[hover(ROWS_TOP + MAX_ROWS)]);
        assert_eq!((menu.tab, menu.row, menu.page), (1, CPU_USAGE_ROW, None));
        let cpu_row = ROWS_TOP + CPU_USAGE_ROW as u16;
        press(
            &mut menu,
            &mut settings,
            &[Input::Click {
                column: 5,
                row: cpu_row,
            }],
        );
        assert_eq!(menu.page.map(|p| p.target), Some(Target::Item(1, 0)));
    }

    #[test]
    fn a_choice_left_open_is_undone_but_a_move_of_the_overlay_kept() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(
            &mut menu,
            &mut settings,
            &[Input::Down, Input::Enter, Input::Right],
        );
        assert_eq!(settings.update_interval_ms, 500);
        settings.overlay_position.x = 321;
        menu.cancel(&mut settings);
        assert_eq!(settings.update_interval_ms, 1000);
        assert_eq!(settings.overlay_position.x, 321);
        press(&mut menu, &mut settings, &[Input::Enter, Input::Right]);
        settings.overlay_position.x = 123;
        press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(
            (settings.update_interval_ms, settings.overlay_position.x),
            (1000, 123)
        );
    }

    #[test]
    fn the_pointer_leaves_an_open_choice_or_typing_where_it_is() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let hover = |row| Input::Hover { column: 5, row };
        press(
            &mut menu,
            &mut settings,
            &[Input::Down, Input::Enter, hover(ROWS_TOP + 3)],
        );
        assert!(menu.choosing.is_some());
        press(&mut menu, &mut settings, &[Input::Right, Input::Enter]);
        assert_eq!((menu.row, settings.update_interval_ms), (1, 500));

        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; 26]);
        inputs.extend([Input::Enter, Input::Down, Input::Enter, hover(ROWS_TOP)]);
        press(&mut menu, &mut settings, &inputs);
        assert_eq!(
            (menu.editing.as_deref(), menu.page.map(|p| p.row)),
            (Some(""), Some(1))
        );
    }

    #[test]
    fn a_click_selects_and_a_second_click_acts() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let stats_tab = tab_spans(&texts())[1].start;
        let click = |row| Input::Click { column: 5, row };
        let cpu_row = ROWS_TOP + CPU_USAGE_ROW as u16;
        press(
            &mut menu,
            &mut settings,
            &[
                Input::Click {
                    column: stats_tab,
                    row: 0,
                },
                click(cpu_row),
            ],
        );
        assert_eq!((menu.tab, menu.row, menu.page), (1, CPU_USAGE_ROW, None));
        press(&mut menu, &mut settings, &[click(cpu_row)]);
        assert_eq!(menu.page.map(|p| p.target), Some(Target::Item(1, 0)));
        press(
            &mut menu,
            &mut settings,
            &[click(ROWS_TOP), Input::Right, Input::Enter],
        );
        assert!(!settings.layout.blocks[1].items[0].shown);
        press(&mut menu, &mut settings, &[click(ROWS_TOP + MAX_ROWS)]);
        assert_eq!(menu.page.map(|p| p.row), Some(0));
    }

    #[test]
    fn screen_shows_tabs_rows_and_the_selection() {
        let theme = Theme::default();
        let screen = screen_of(&Menu::default(), &Settings::default(), &readable());
        assert!(row(&screen, 0).starts_with(" Settings"));
        assert!(row(&screen, 0).ends_with("[General]   Statistics    Profiles    Info"));
        assert!(row(&screen, 1).ends_with("1/12"));
        assert!(row(&screen, 2).starts_with("  Language"));
        assert!(row(&screen, 2).ends_with("automatic"));
        assert!(row(&screen, 3).ends_with("1000 ms"));
        assert!(row(&screen, FOOTER_Y).ends_with("F10 hide  F9 hide overlay"));
        let selection = color(theme.selection);
        assert_eq!(screen.buffer[(0, 2)].bg, selection);
        assert_ne!(screen.buffer[(0, 3)].bg, selection);
    }

    #[test]
    fn the_footer_names_the_keys_chosen() {
        let mut settings = Settings::default();
        settings.step(Setting::MenuKey, false);
        settings.step(Setting::HideKey, true);
        let screen = screen_of(&Menu::default(), &settings, &readable());
        assert!(row(&screen, FOOTER_Y).ends_with("F8 hide  F10 hide overlay"));
    }

    #[test]
    fn general_tab_offers_how_lows_are_taken() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 9).starts_with("  Lows"));
        assert!(row(&screen, 9).ends_with("percentile"));
        press(&mut menu, &mut settings, &[Input::Down; 7]);
        press(
            &mut menu,
            &mut settings,
            &[Input::Enter, Input::Right, Input::Enter],
        );
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 9).ends_with("average of worst"));
    }

    #[test]
    fn general_tab_shows_the_opacities_and_the_scale() {
        let screen = screen_of(&Menu::default(), &Settings::default(), &readable());
        let rows = [
            (4, "  Window opacity", "theme"),
            (5, "  Text opacity", "100%"),
            (6, "  Graph opacity", "100%"),
            (7, "  Overlay scale", "100%"),
            (8, "  Menu scale", "100%"),
        ];
        for (y, label, value) in rows {
            assert!(row(&screen, y).starts_with(label), "{label}");
            assert!(row(&screen, y).ends_with(value), "{label}");
        }
    }

    #[test]
    fn stats_rows_list_each_block_with_its_metrics_indented() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Right]);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(
            labels(&screen, MAX_ROWS),
            [
                "Frames",
                "  FPS",
                "  Frame generation FPS",
                "  Frame time and graph",
                "  1% low",
                "  0.1% low",
                "  Latency to display",
                "  Click to display latency",
                "  PC latency (NVIDIA Reflex)",
                "  GPU Busy",
                "  Presentation mode",
                "  Dropped frames (30 s)",
                "  [ + ]",
                "CPU",
                "  CPU usage",
                "  CPU temperature",
            ]
        );
        assert!(row(&screen, 1).ends_with("1/110"));
        assert!(row(&screen, ROWS_TOP + 13).ends_with("CPU"));
        assert!(row(&screen, FOOTER_Y).contains("Shift+Up/Down move"));
    }

    #[test]
    fn a_longer_list_scrolls_to_keep_the_selection_shown() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let second = Component {
            kind: Kind::Gpu,
            index: 1,
        };
        settings.layout.add_detected(&[second]);
        let count = Tab::Stats.rows(&settings).len();
        assert_eq!(count, 86 + 2 * 29);
        press(&mut menu, &mut settings, &[Input::Right]);
        press(&mut menu, &mut settings, &vec![Input::Down; count]);
        let screen = screen_of(&menu, &settings, &readable());
        let shown = labels(&screen, MAX_ROWS);
        assert_eq!(shown[3], "  [ + ]");
        assert_eq!(shown[0], "  CPU time in interrupts (%)");
        assert_eq!(shown[7], "Program");
        assert_eq!(shown[13], "  Spectrack version");
        assert_eq!(shown[15], "[ + ]");
        assert!(row(&screen, 1).ends_with("144/144"));
        let bottom = ROWS_TOP + MAX_ROWS - 1;
        let selection = color(Theme::default().selection);
        assert_eq!(screen.buffer[(0, bottom)].bg, selection);
        let click = Input::Click {
            column: 5,
            row: ROWS_TOP,
        };
        press(&mut menu, &mut settings, &[click]);
        assert_eq!(menu.row, count - MAX_ROWS as usize);
    }

    #[test]
    fn the_wheel_scrolls_the_list_and_selects_the_row_under_the_pointer() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let wheel = |notches, row| Input::Wheel {
            notches,
            column: 5,
            row,
        };
        press(&mut menu, &mut settings, &[Input::Right]);
        let unscrolled = labels(&screen_of(&menu, &settings, &readable()), MAX_ROWS);
        press(&mut menu, &mut settings, &[wheel(1, ROWS_TOP + 1)]);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(labels(&screen, 1)[0], unscrolled[WHEEL_ROWS]);
        assert_eq!(menu.row, WHEEL_ROWS + 1);

        let count = Tab::Stats.rows(&settings).len();
        press(&mut menu, &mut settings, &[wheel(40, FOOTER_Y)]);
        assert_eq!(menu.top, count - MAX_ROWS as usize);
        assert_eq!(menu.row, count - MAX_ROWS as usize);
        press(&mut menu, &mut settings, &[Input::Down]);
        assert_eq!(menu.top, count - MAX_ROWS as usize);
        let kept = menu.row;
        press(&mut menu, &mut settings, &[wheel(-40, FOOTER_Y)]);
        assert_eq!((menu.top, menu.row), (0, kept.min(MAX_ROWS as usize - 1)));
    }

    #[test]
    fn going_up_from_the_bottom_keeps_the_view_until_the_top_edge() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let count = Tab::Stats.rows(&settings).len();
        let mut inputs = vec![Input::Right];
        inputs.extend(vec![Input::Down; count]);
        press(&mut menu, &mut settings, &inputs);
        let bottom = labels(&screen_of(&menu, &settings, &readable()), MAX_ROWS);
        press(
            &mut menu,
            &mut settings,
            &vec![Input::Up; MAX_ROWS as usize - 1],
        );
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(labels(&screen, MAX_ROWS), bottom);
        press(&mut menu, &mut settings, &[Input::Up]);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(labels(&screen, 2)[1], bottom[0]);
    }

    #[test]
    fn the_wheel_leaves_an_open_choice_or_typing_where_it_is() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let wheel = Input::Wheel {
            notches: 1,
            column: 5,
            row: ROWS_TOP,
        };
        press(&mut menu, &mut settings, &[Input::Down, Input::Enter]);
        let before = menu.clone();
        press(&mut menu, &mut settings, &[wheel]);
        assert_eq!(menu, before);

        let mut inputs = vec![Input::Escape, Input::Right];
        inputs.extend(vec![Input::Down; 40]);
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        let before = menu.clone();
        press(&mut menu, &mut settings, &[wheel]);
        assert_eq!(menu, before);
    }

    #[test]
    fn shift_moves_a_metric_within_its_block_and_a_block_as_a_whole() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; CPU_USAGE_ROW]);
        inputs.push(Input::MoveDown);
        press(&mut menu, &mut settings, &inputs);
        let cpu: Vec<Metric> = settings.layout.blocks[1]
            .items
            .iter()
            .map(|i| i.metric)
            .collect();
        assert_eq!(
            cpu[..3],
            [Metric::Temperature, Metric::Usage, Metric::ThreadUsage]
        );
        assert_eq!(menu.row, CPU_USAGE_ROW + 1);

        press(
            &mut menu,
            &mut settings,
            &[Input::Up, Input::Up, Input::MoveDown],
        );
        let kinds: Vec<Kind> = settings
            .layout
            .blocks
            .iter()
            .map(|b| b.component.unwrap().kind)
            .collect();
        let rest = [
            Kind::Memory,
            Kind::Disk,
            Kind::Network,
            Kind::Kernel,
            Kind::Board,
            Kind::Windows,
            Kind::Battery,
            Kind::Program,
            Kind::Spectrack,
        ];
        assert_eq!(kinds[..3], [Kind::Frames, Kind::Gpu, Kind::Cpu]);
        assert_eq!(kinds[3..], rest);
        assert_eq!(menu.row, 18 + 29);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(
            row(&screen, menu.selected_y())
                .trim_start()
                .starts_with("CPU ")
        );
    }

    /// `(key, text)` of every locale line whose key passes `wanted`.
    fn locale_texts(wanted: fn(&str) -> bool) -> Vec<(&'static str, &'static str)> {
        let locales = [
            include_str!("../../core/locales/en.json"),
            include_str!("../../core/locales/pt-BR.json"),
            include_str!("../../core/locales/zh-CN.json"),
            include_str!("../../core/locales/zh-TW.json"),
        ];
        locales
            .iter()
            .flat_map(|source| source.lines())
            .filter_map(|line| {
                let (key, text) = line.trim().split_once("\": \"")?;
                let key = key.trim_start_matches('"');
                let text = text.trim_end_matches(',').trim_end_matches('"');
                wanted(key).then_some((key, text))
            })
            .collect()
    }

    #[test]
    fn every_description_fits_its_row_in_every_language() {
        // The description row does not wrap, so a longer text is cut.
        let descriptions =
            locale_texts(|key| key.starts_with("description.") || key.ends_with(".description"));
        for (key, text) in &descriptions {
            assert!(width(text) <= WIDTH, "{key} {} > {WIDTH}", width(text));
        }
        assert!(descriptions.len() > 40, "{}", descriptions.len());
    }

    #[test]
    fn every_setting_label_ends_before_its_value_in_every_language() {
        // A label as wide as the gap would touch the value after it.
        let room = VALUE_X - LABEL_X - 1;
        let labels = locale_texts(|key| {
            let setting = key.starts_with("setting.") && !key.ends_with(".description");
            setting || key.starts_with("page.")
        });
        for (key, text) in &labels {
            assert!(width(text) <= room, "{key} {} > {room}", width(text));
        }
        assert!(labels.len() > 20, "{}", labels.len());
    }

    #[test]
    fn every_footer_fits_its_row_in_every_language() {
        // Drawn from column 1 and not wrapped.
        let footers = locale_texts(|key| key.starts_with("menu.footer"));
        for (key, text) in &footers {
            // The longest key names.
            let shown = text
                .replace("{key}", "Ctrl+F12")
                .replace("{hide}", "Ctrl+F11");
            assert!(width(&shown) < WIDTH, "{key} {} {shown}", width(&shown));
        }
        assert!(footers.len() >= 20, "{}", footers.len());
    }

    #[test]
    fn every_metric_name_ends_before_its_value_in_every_language() {
        // Indented under its block's header, a metric has two columns less.
        let room = VALUE_X - LABEL_X - 1 - 2;
        let names = locale_texts(|key| key.starts_with("item."));
        let long: Vec<String> = names
            .iter()
            .filter(|(_, text)| width(text) > room)
            .map(|(key, text)| format!("{key} {} {text}", width(text)))
            .collect();
        assert!(long.is_empty(), "> {room}:\n{}", long.join("\n"));
        assert!(names.len() > 60, "{}", names.len());
    }

    #[test]
    fn a_page_offers_only_the_choices_of_its_metric_and_esc_goes_back() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(
            &mut menu,
            &mut settings,
            &[Input::Right, Input::Down, Input::Enter],
        );
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(
            labels(&screen, 5),
            ["Show", "Size", "Color", "Hex color", "Delete"]
        );
        assert!(row(&screen, 1).starts_with(" Frames / FPS"));
        assert_eq!(row(&screen, ROWS_TOP + 5), "");

        let mut inputs = vec![Input::Escape];
        inputs.extend([Input::Down; CPU_USAGE_ROW - 1]);
        inputs.extend([
            Input::Enter,
            Input::Down,
            Input::Enter,
            Input::Right,
            Input::Enter,
        ]);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(
            labels(&screen, 5),
            ["Show", "Graph", "Color", "Hex color", "Label"]
        );
        assert!(row(&screen, ROWS_TOP + 1).ends_with("usage bar"));
        assert_eq!(settings.layout.blocks[1].items[0].graph, Graph::UsageFill);

        press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!((menu.row, menu.page), (CPU_USAGE_ROW, None));
    }

    #[test]
    fn typing_sets_a_label_within_its_width_and_esc_cancels() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; CPU_USAGE_ROW]);
        inputs.push(Input::Enter);
        inputs.extend([Input::Down; 4]);
        inputs.push(Input::Enter);
        inputs.extend(typed("Tempx"));
        inputs.push(Input::Backspace);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 4).ends_with("Temp_"));
        assert!(row(&screen, FOOTER_Y).contains("Esc cancel"));

        press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(menu.editing, None);
        assert!(menu.page.is_some());
        let mut inputs = vec![Input::Enter];
        inputs.extend(typed("Usage of the CPU"));
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        let label = settings.layout.blocks[1].items[0].label.as_deref();
        assert_eq!(label, Some("Usage of the"));
    }

    #[test]
    fn a_typed_hex_color_is_kept_only_when_whole() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; CPU_USAGE_ROW]);
        inputs.extend([Input::Enter, Input::Down, Input::Down, Input::Down]);
        inputs.push(Input::Enter);
        inputs.extend(typed("#7dbcg"));
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        assert_eq!(menu.editing.as_deref(), Some("#7dbc"));

        press(
            &mut menu,
            &mut settings,
            &[typed("ff"), vec![Input::Enter]].concat(),
        );
        let item = |s: &Settings| s.layout.blocks[1].items[0].color;
        assert_eq!(item(&settings), Some(Rgb(0x7D, 0xBC, 0xFF)));
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 2).ends_with("blue"));
        assert!(row(&screen, ROWS_TOP + 3).ends_with("#7DBCFF"));

        let mut inputs = vec![Input::Enter];
        inputs.extend([Input::Backspace; 7]);
        inputs.extend(typed("102030"));
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 2).ends_with("#102030"));
    }

    #[test]
    fn clearing_the_hex_color_goes_back_to_the_theme() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        settings.set_color(1, 0, "#102030");
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; CPU_USAGE_ROW]);
        inputs.extend([Input::Enter, Input::Down, Input::Down, Input::Down]);
        inputs.push(Input::Enter);
        inputs.extend([Input::Backspace; 7]);
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        assert_eq!(settings.layout.blocks[1].items[0].color, None);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 3).ends_with("theme"));
    }

    #[test]
    fn the_last_plus_makes_a_named_category_with_a_plus_of_its_own() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Right, Input::Up]);
        press(&mut menu, &mut settings, &[Input::Down; 86 + 29]);
        let last = ROWS_TOP + MAX_ROWS - 1;
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, last).starts_with("  [ + ]"));
        assert!(row(&screen, last).ends_with("new category"));

        let mut inputs = vec![Input::Enter];
        inputs.extend(typed("Temps"));
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        let category = &settings.layout.blocks[12];
        assert_eq!(
            (category.component, category.custom_title.as_str()),
            (None, "Temps")
        );
        assert_eq!(menu.row, 80 + 29);
        press(&mut menu, &mut settings, &[Input::Down, Input::Down]);
        let screen = screen_of(&menu, &settings, &readable());
        assert_eq!(
            labels(&screen, MAX_ROWS)[MAX_ROWS as usize - 3..],
            ["Temps", "  [ + ]", "[ + ]"]
        );
        assert!(row(&screen, last - 1).ends_with("add a metric"));
    }

    #[test]
    fn a_category_plus_lists_what_it_lacks_and_enter_adds_a_copy() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        settings.add_category("Temps");
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; 81 + 29]);
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 1).starts_with(" Temps / [ + ]"));
        assert_eq!(labels(&screen, 2), ["FPS", "Frame generation FPS"]);
        assert!(row(&screen, ROWS_TOP + 11).ends_with("CPU"));

        press(
            &mut menu,
            &mut settings,
            &[[Input::Down; 12].as_slice(), &[Input::Enter]].concat(),
        );
        let added = &settings.layout.blocks[12].items;
        assert_eq!(added.len(), 1);
        assert_eq!(
            (added[0].metric, added[0].shown),
            (Metric::Temperature, true)
        );
        assert_eq!(settings.layout.blocks[1].items.len(), 11);
        assert_eq!((menu.page, menu.row), (None, 81 + 29));

        press(&mut menu, &mut settings, &[Input::Down, Input::Enter]);
        assert_eq!(menu.rows(&settings).len(), 55 + 29);
    }

    #[test]
    fn a_default_block_has_a_plus_too() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; 25]);
        inputs.push(Input::Enter);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, 1).starts_with(" CPU / [ + ]"));
        assert_eq!(labels(&screen, 13)[11..], ["GPU usage", "GPU temperature"]);

        press(
            &mut menu,
            &mut settings,
            &[[Input::Down; 12].as_slice(), &[Input::Enter]].concat(),
        );
        let cpu = &settings.layout.blocks[1].items;
        let added = (cpu[11].component.kind, cpu[11].metric);
        assert_eq!(added, (Kind::Gpu, Metric::Temperature));
        assert_eq!(settings.layout.blocks[2].items.len(), 3 + 29);
    }

    #[test]
    fn delete_rows_remove_a_metric_or_any_block() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right, Input::Down, Input::Enter];
        inputs.extend([Input::Down; 4]);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, ROWS_TOP + 4).starts_with("  Delete"));
        press(&mut menu, &mut settings, &[Input::Enter]);
        assert_eq!(settings.layout.blocks[0].items.len(), 10);
        assert_eq!((menu.page, menu.row), (None, 1));

        press(
            &mut menu,
            &mut settings,
            &[Input::Up, Input::Enter, Input::Enter],
        );
        let first = settings.layout.blocks[0].component;
        assert_eq!(first, Some(Component::first(Kind::Cpu)));
        assert_eq!((menu.page, menu.row), (None, 0));
    }

    #[test]
    fn a_typed_block_title_is_chosen() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; 26]);
        inputs.extend([Input::Enter, Input::Down, Input::Enter]);
        inputs.extend(typed("GPU1"));
        inputs.extend([Input::Enter, Input::Escape]);
        press(&mut menu, &mut settings, &inputs);
        assert_eq!(settings.layout.blocks[2].title, Title::Custom);
        let screen = screen_of(&menu, &settings, &readable());
        assert!(row(&screen, menu.selected_y()).ends_with("GPU1"));
    }

    #[test]
    fn an_unreadable_metric_says_why_and_its_page_still_deletes_it() {
        let mut snapshot = readable();
        let cpu_temperature = snapshot
            .readings
            .iter_mut()
            .find(|r| r.component.kind == Kind::Cpu && r.metric == Metric::Temperature);
        cpu_temperature.unwrap().support = Support::NeedsPawnIo;
        snapshot
            .readings
            .retain(|r| !(r.component.kind == Kind::Gpu && r.metric == Metric::Temperature));
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; CPU_USAGE_ROW + 1]);
        press_with(&mut menu, &mut settings, &snapshot, &inputs);
        let screen = screen_of(&menu, &settings, &snapshot);
        let cpu_temperature = row(&screen, ROWS_TOP + CPU_USAGE_ROW as u16 + 1);
        assert!(cpu_temperature.ends_with("needs administrator and the PawnIO driver"));
        let value_color = screen.buffer[(VALUE_X, ROWS_TOP + CPU_USAGE_ROW as u16 + 1)].fg;
        assert_eq!(value_color, color(Theme::default().text));
        assert!(row(&screen, DESCRIPTION_Y).contains("PawnIO"));
        // Without its page an item added from [ + ] that this machine cannot
        // read could only go with its whole block (review, 2026-12-14).
        let cpu_temperatures = |settings: &Settings| {
            let items = settings.layout.blocks.iter().flat_map(|block| &block.items);
            let cpu = |item: &&Item| item.component.kind == Kind::Cpu;
            items
                .filter(cpu)
                .filter(|item| item.metric == Metric::Temperature)
                .count()
        };
        let before = cpu_temperatures(&settings);
        press_with(&mut menu, &mut settings, &snapshot, &[Input::Enter]);
        assert!(matches!(
            menu.page.map(|page| page.target),
            Some(Target::Item(..))
        ));
        press_with(&mut menu, &mut settings, &snapshot, &[Input::Down; 30]);
        press_with(&mut menu, &mut settings, &snapshot, &[Input::Enter]);
        assert_eq!(cpu_temperatures(&settings), before - 1);
        press_with(&mut menu, &mut settings, &snapshot, &[Input::Down; 12]);
        let screen = screen_of(&menu, &settings, &snapshot);
        assert!(row(&screen, menu.selected_y()).ends_with("not supported"));
    }

    #[test]
    fn chinese_tabs_take_two_columns_per_character() {
        let texts = Texts::load(Language::ZhCn);
        let mut menu = Menu::default();
        let (settings, snapshot) = (Settings::default(), readable());
        for _ in 0..3 {
            menu.handle(Input::Right, &mut Settings::default(), &snapshot, &texts);
        }
        let screen = menu.screen(&settings, &snapshot, &Theme::default(), &texts);
        assert_eq!(screen.buffer[(WIDTH - 2, 0)].symbol(), "]");
        assert_eq!(screen.buffer[(WIDTH - 6, 0)].symbol(), "信");
    }

    #[test]
    fn a_bridged_sensor_is_offered_by_its_source_s_label_and_device() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        settings.layout.add_bridged(&[BridgeSensor {
            key: "hwinfo:f0000300:0:01000000".into(),
            group: "CPU [#0]: AMD Ryzen 7 9800X3D".into(),
            label: "CPU (Tctl/Tdie)".into(),
            value: 61.0,
            unit: "°C".into(),
        }]);
        settings.add_category("Temps");
        let count = settings.layout.addable(12).len();
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; 81 + 29]);
        inputs.push(Input::Enter);
        inputs.extend(vec![Input::Down; count - 1]);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        let offered = row(&screen, menu.selected_y());
        assert!(
            offered.trim_start().starts_with("CPU (Tctl/Tdie)"),
            "{offered}"
        );
        assert!(
            offered.ends_with("CPU [#0]: AMD Ryzen 7 9800X3D"),
            "{offered}"
        );

        press(&mut menu, &mut settings, &[Input::Enter]);
        let added = &settings.layout.blocks[12].items;
        assert_eq!(
            (added[0].component.kind, added[0].metric),
            (Kind::Bridge, Metric::Bridge)
        );
        let screen = screen_of(&menu, &settings, &readable());
        let shown = row(&screen, menu.selected_y());
        assert!(shown.trim_start().starts_with("CPU (Tctl/Tdie)"), "{shown}");
    }

    #[test]
    fn a_long_bridged_label_is_cut_where_its_value_starts() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        settings.layout.add_bridged(&[BridgeSensor {
            key: "hwinfo:e0002000:0:02000005".into(),
            group: "GPU".into(),
            label: "Limite de desempenho - Tensão máxima de operação".into(),
            value: 70.0,
            unit: "°C".into(),
        }]);
        settings.add_category("Temps");
        let count = settings.layout.addable(12).len();
        let mut inputs = vec![Input::Right];
        inputs.extend([Input::Down; 81 + 29]);
        inputs.push(Input::Enter);
        inputs.extend(vec![Input::Down; count - 1]);
        press(&mut menu, &mut settings, &inputs);
        let screen = screen_of(&menu, &settings, &readable());
        let offered = row(&screen, menu.selected_y());
        let cut: String = "Limite de desempenho - Tensão máxima de operação"
            .chars()
            .take(LABEL_WIDTH.into())
            .collect();
        assert_eq!(offered.trim_start(), format!("{cut} GPU"));
    }
}
