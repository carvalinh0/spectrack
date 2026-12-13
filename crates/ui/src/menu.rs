//! The settings menu, laid out after `configurações.png`: title and tabs, the
//! tab's subtitle with the selected row's position, one row per setting, the
//! selected setting's description and the shortcut footer.

use crate::{Screen, width};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Style};
use spectrack_core::display::Layout;
use spectrack_core::i18n::Texts;
use spectrack_core::reading::{Kind, Metric};
use spectrack_core::settings::{Setting, Settings};
use spectrack_core::theme::{Rgb, Theme};
use spectrack_render::Primitive;
use std::ops::Range;

/// Fits the Portuguese footer, the longest line, with a margin.
const WIDTH: u16 = 74;
const ROWS_TOP: u16 = 2;
/// Rows of the longest tab, the items of `Layout::default`, so the menu keeps
/// its size across tabs.
const MAX_ROWS: u16 = 11;
const DESCRIPTION_Y: u16 = ROWS_TOP + MAX_ROWS + 1;
const FOOTER_Y: u16 = DESCRIPTION_Y + 3;
const HEIGHT: u16 = FOOTER_Y + 1;
const LABEL_X: u16 = 2;
const VALUE_X: u16 = 32;
const TAB_GAP: u16 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    General,
    Stats,
}

const TABS: [Tab; 2] = [Tab::General, Tab::Stats];

impl Tab {
    fn settings(self, layout: &Layout) -> Vec<Setting> {
        match self {
            Tab::General => vec![Setting::Language, Setting::UpdateInterval],
            Tab::Stats => layout
                .blocks
                .iter()
                .enumerate()
                .flat_map(|(block, b)| {
                    (0..b.items.len()).map(move |item| Setting::Item { block, item })
                })
                .collect(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tab::General => "menu.tab.general",
            Tab::Stats => "menu.tab.stats",
        }
    }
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
    Click { column: u16, row: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Stay,
    Close,
}

/// Which tab and row are selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Menu {
    tab: usize,
    row: usize,
}

impl Menu {
    /// Up and Down move between rows, Left and Right between tabs, both
    /// stopping at the ends; Enter changes the selected setting. A click
    /// selects a tab or a row, and a click on the selected row changes it.
    pub fn handle(&mut self, input: Input, settings: &mut Settings, texts: &Texts) -> Action {
        match input {
            Input::Up => self.row = self.row.saturating_sub(1),
            Input::Down => self.row = (self.row + 1).min(self.rows(settings).len() - 1),
            Input::Left => self.select_tab(self.tab.saturating_sub(1)),
            Input::Right => self.select_tab((self.tab + 1).min(TABS.len() - 1)),
            Input::Enter => settings.cycle(self.selected(settings)),
            Input::Escape => return Action::Close,
            Input::Click { column, row } => self.click(column, row, settings, texts),
        }
        Action::Stay
    }

    pub fn screen(
        &self,
        settings: &Settings,
        theme: &Theme,
        texts: &Texts,
        hide_key: &str,
    ) -> Screen {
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

        let tab = TABS[self.tab];
        put(
            &mut buffer,
            1,
            1,
            texts.get(&format!("{}.subtitle", tab.key())),
            theme.text,
        );
        let rows = self.rows(settings);
        let counter = format!("{}/{}", self.row + 1, rows.len());
        put(
            &mut buffer,
            WIDTH - 1 - width(&counter),
            1,
            &counter,
            theme.text,
        );

        for (index, setting) in rows.iter().enumerate() {
            let y = ROWS_TOP + index as u16;
            if index == self.row {
                buffer.set_style(
                    Rect::new(0, y, WIDTH, 1),
                    Style::new().bg(color(theme.selection)),
                );
            }
            put(
                &mut buffer,
                LABEL_X,
                y,
                texts.get(&label_key(*setting, settings)),
                theme.strong,
            );
            put(
                &mut buffer,
                VALUE_X,
                y,
                &value(*setting, settings, texts),
                theme.value,
            );
        }

        let description = texts.get(description_key(self.selected(settings)));
        put(&mut buffer, 1, DESCRIPTION_Y, description, theme.strong);
        put(
            &mut buffer,
            1,
            DESCRIPTION_Y + 1,
            texts.get("menu.applies_now"),
            theme.note,
        );
        let footer = texts.get("menu.footer").replace("{key}", hide_key);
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

    fn rows(&self, settings: &Settings) -> Vec<Setting> {
        TABS[self.tab].settings(&settings.layout)
    }

    fn selected(&self, settings: &Settings) -> Setting {
        self.rows(settings)[self.row]
    }

    fn select_tab(&mut self, tab: usize) {
        if tab != self.tab {
            self.tab = tab;
            self.row = 0;
        }
    }

    fn click(&mut self, column: u16, row: u16, settings: &mut Settings, texts: &Texts) {
        if row == 0 {
            if let Some(tab) = tab_spans(texts).iter().position(|s| s.contains(&column)) {
                self.select_tab(tab);
            }
            return;
        }
        let index = row.checked_sub(ROWS_TOP).map(usize::from);
        match index.filter(|i| *i < self.rows(settings).len()) {
            Some(index) if index == self.row => settings.cycle(self.selected(settings)),
            Some(index) => self.row = index,
            None => {}
        }
    }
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

/// An item's label names its component too, since a metric such as usage
/// repeats in every block.
fn label_key(setting: Setting, settings: &Settings) -> String {
    match setting {
        Setting::Language => "setting.language".to_string(),
        Setting::UpdateInterval => "setting.update_interval".to_string(),
        Setting::Item { block, item } => {
            let block = &settings.layout.blocks[block];
            format!(
                "item.{}.{}",
                kind_key(block.component.kind),
                metric_key(block.items[item].metric)
            )
        }
    }
}

fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Frames => "frames",
        Kind::Cpu => "cpu",
        Kind::Gpu => "gpu",
        Kind::Memory => "memory",
    }
}

fn metric_key(metric: Metric) -> &'static str {
    match metric {
        Metric::Fps => "fps",
        Metric::FrameGeneration => "frame_generation",
        Metric::FrameTime => "frame_time",
        Metric::Low1 => "low_1",
        Metric::Low01 => "low_01",
        Metric::Usage => "usage",
        Metric::Temperature => "temperature",
        Metric::Memory => "memory",
    }
}

fn description_key(setting: Setting) -> &'static str {
    match setting {
        Setting::Language => "setting.language.description",
        Setting::UpdateInterval => "setting.update_interval.description",
        _ => "setting.section.description",
    }
}

fn value(setting: Setting, settings: &Settings, texts: &Texts) -> String {
    let text = match setting {
        Setting::Language => match settings.language {
            Some(language) => {
                return texts
                    .get(&format!("language.{}", language.code()))
                    .to_string();
            }
            None => texts.get("value.auto"),
        },
        Setting::UpdateInterval => return format!("{} ms", settings.update_interval_ms),
        Setting::Item { block, item } if settings.layout.blocks[block].items[item].shown => {
            texts.get("value.on")
        }
        Setting::Item { .. } => texts.get("value.off"),
    };
    text.to_string()
}

fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

fn put(buffer: &mut Buffer, x: u16, y: u16, text: &str, rgb: Rgb) {
    buffer.set_string(x, y, text, Style::new().fg(color(rgb)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectrack_core::i18n::Language;

    fn texts() -> Texts {
        Texts::load(Language::En)
    }

    fn press(menu: &mut Menu, settings: &mut Settings, inputs: &[Input]) -> Action {
        let texts = texts();
        let mut action = Action::Stay;
        for input in inputs {
            action = menu.handle(*input, settings, &texts);
        }
        action
    }

    fn row(screen: &Screen, y: u16) -> String {
        (0..screen.buffer.area.width)
            .map(|x| screen.buffer[(x, y)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn rows_and_tabs_stop_at_the_ends() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Up]);
        assert_eq!(menu, Menu { tab: 0, row: 0 });
        press(
            &mut menu,
            &mut settings,
            &[Input::Down, Input::Down, Input::Down],
        );
        assert_eq!(menu, Menu { tab: 0, row: 1 });
        press(&mut menu, &mut settings, &[Input::Left]);
        assert_eq!(menu, Menu { tab: 0, row: 1 });
        press(&mut menu, &mut settings, &[Input::Right, Input::Right]);
        assert_eq!(menu, Menu { tab: 1, row: 0 });
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn enter_changes_the_selected_setting_and_esc_closes() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(&mut menu, &mut settings, &[Input::Down, Input::Enter]);
        assert_eq!(settings.update_interval_ms, 500);
        assert_eq!(settings.language, None);
        let action = press(&mut menu, &mut settings, &[Input::Escape]);
        assert_eq!(action, Action::Close);
    }

    #[test]
    fn a_click_selects_and_a_second_click_changes() {
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        let stats_tab = tab_spans(&texts())[1].start;
        let cpu_row = ROWS_TOP + 5;
        let cpu_usage = |s: &Settings| s.layout.blocks[1].items[0].shown;
        press(
            &mut menu,
            &mut settings,
            &[Input::Click {
                column: stats_tab,
                row: 0,
            }],
        );
        press(
            &mut menu,
            &mut settings,
            &[Input::Click {
                column: 5,
                row: cpu_row,
            }],
        );
        assert_eq!(menu, Menu { tab: 1, row: 5 });
        assert!(cpu_usage(&settings));
        press(
            &mut menu,
            &mut settings,
            &[Input::Click {
                column: 5,
                row: cpu_row,
            }],
        );
        assert!(!cpu_usage(&settings));
        press(
            &mut menu,
            &mut settings,
            &[Input::Click {
                column: 5,
                row: ROWS_TOP + MAX_ROWS,
            }],
        );
        assert_eq!(menu, Menu { tab: 1, row: 5 });
    }

    #[test]
    fn stats_rows_name_each_item_of_the_layout() {
        let mut menu = Menu::default();
        menu.handle(Input::Right, &mut Settings::default(), &texts());
        let screen = menu.screen(&Settings::default(), &Theme::default(), &texts(), "F10");
        let labels: Vec<String> = (0..MAX_ROWS)
            .map(|y| {
                row(&screen, ROWS_TOP + y)[LABEL_X.into()..VALUE_X.into()]
                    .trim()
                    .to_string()
            })
            .collect();
        assert_eq!(
            labels,
            [
                "FPS",
                "Frame generation FPS",
                "Frame time and graph",
                "1% low",
                "0.1% low",
                "CPU usage",
                "CPU temperature",
                "GPU usage",
                "GPU temperature",
                "VRAM in use",
                "RAM in use",
            ]
        );
        assert!(row(&screen, 1).ends_with("1/11"));
    }

    #[test]
    fn screen_shows_tabs_rows_and_the_selection() {
        let theme = Theme::default();
        let screen = Menu::default().screen(&Settings::default(), &theme, &texts(), "F10");
        assert!(row(&screen, 0).starts_with(" Settings"));
        assert!(row(&screen, 0).ends_with("[General]   Statistics"));
        assert!(row(&screen, 1).ends_with("1/2"));
        assert!(row(&screen, 2).starts_with("  Language"));
        assert!(row(&screen, 2).ends_with("automatic"));
        assert!(row(&screen, 3).ends_with("1000 ms"));
        assert!(row(&screen, FOOTER_Y).ends_with("F10 hide"));
        let selection = color(theme.selection);
        assert_eq!(screen.buffer[(0, 2)].bg, selection);
        assert_ne!(screen.buffer[(0, 3)].bg, selection);
    }

    #[test]
    fn screen_follows_the_tab_and_the_changed_value() {
        let theme = Theme::default();
        let (mut menu, mut settings) = (Menu::default(), Settings::default());
        press(
            &mut menu,
            &mut settings,
            &[Input::Right, Input::Down, Input::Enter],
        );
        let screen = menu.screen(&settings, &theme, &texts(), "F10");
        assert!(row(&screen, 0).ends_with(" General   [Statistics]"));
        assert!(row(&screen, ROWS_TOP + 1).ends_with("off"));
        assert_eq!(screen.buffer[(0, ROWS_TOP + 1)].bg, color(theme.selection));
    }

    #[test]
    fn chinese_tabs_take_two_columns_per_character() {
        let texts = Texts::load(Language::ZhCn);
        let mut menu = Menu::default();
        menu.handle(Input::Right, &mut Settings::default(), &texts);
        let screen = menu.screen(&Settings::default(), &Theme::default(), &texts, "F10");
        assert_eq!(screen.buffer[(WIDTH - 2, 0)].symbol(), "]");
        assert_eq!(screen.buffer[(WIDTH - 6, 0)].symbol(), "统");
    }
}
