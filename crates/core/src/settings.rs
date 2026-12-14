//! What the user changes in the settings menu. Each setting moves through a
//! fixed list of choices, so the menu needs only "next" and a bad value
//! cannot be entered.

use crate::display::{self, Block, COLORS, Item, Layout, TITLES, Title};
use crate::frames::Lows;
use crate::i18n::Language;
use crate::theme::{Rgb, Theme};

/// `None` is automatic: the language of Windows, as `Language::from_locale_name`
/// maps it.
pub const LANGUAGES: [Option<Language>; 5] = [
    None,
    Some(Language::En),
    Some(Language::PtBr),
    Some(Language::ZhCn),
    Some(Language::ZhTw),
];

/// How often sensors are read and the overlay redrawn. One second is the
/// usual default of HWiNFO and Afterburner; faster costs CPU time.
pub const UPDATE_INTERVALS_MS: [u32; 3] = [1000, 500, 250];

/// Opacity of the overlay's background, in percent; `None` is the theme's.
/// Steps of 10% are fine enough to suit a game's brightness and few enough to
/// cycle with Enter; 0% leaves only text and graphs over the game.
pub const WINDOW_OPACITIES: [Option<u8>; 12] = [
    None,
    Some(100),
    Some(90),
    Some(80),
    Some(70),
    Some(60),
    Some(50),
    Some(40),
    Some(30),
    Some(20),
    Some(10),
    Some(0),
];

/// Opacity of the overlay's text, and apart of its graphs, in percent. It
/// stops at 20%: fainter text cannot be read over a game.
pub const CONTENT_OPACITIES: [u8; 9] = [100, 90, 80, 70, 60, 50, 40, 30, 20];

/// Size of the overlay, in percent of the 22 px Terminus. The menu uses the same steps. Each step is a
/// Terminus size embedded in `render` (22, 28, 32 px; 200% draws 22 px twice
/// as large), so strokes stay whole pixels instead of a blurred stretch.
pub const OVERLAY_SCALES: [u16; 4] = [100, 125, 150, 200];

/// A global key: F1 to F12, with Ctrl held or not. Function keys are what
/// games bind least, and Ctrl keeps a pair apart on the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Shortcut {
    pub control: bool,
    /// 1 to 12.
    pub function: u8,
}

impl Shortcut {
    pub fn name(self) -> String {
        let ctrl = if self.control { "Ctrl+" } else { "" };
        format!("{ctrl}F{}", self.function)
    }
}

/// F1 to F12, then Ctrl+F1 to Ctrl+F12.
pub const SHORTCUTS: [Shortcut; 24] = {
    let mut all = [Shortcut {
        control: false,
        function: 1,
    }; 24];
    let mut i = 0;
    while i < 24 {
        all[i] = Shortcut {
            control: i >= 12,
            function: (i % 12) as u8 + 1,
        };
        i += 1;
    }
    all
};

/// What the overlay's `Placement` is measured from: the window in focus, so
/// the overlay moves with the window whose frames it shows, or its monitor.
/// Replaces game detection (user ruling, 2026-12-14): the overlay is always
/// on, and the hide key takes it away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Anchor {
    Window,
    Monitor,
}

pub const ANCHORS: [Anchor; 2] = [Anchor::Window, Anchor::Monitor];

/// The grid font of the overlay and the menu. Terminus Bold is the weight
/// measured on `infos.png`; a monospaced font installed on Windows is kept by
/// its family name (decision of 2026-12-13).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FontChoice {
    #[default]
    TerminusBold,
    TerminusNormal,
    Installed(String),
}

/// The three profiles the app starts with are named in the user's language
/// until renamed.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ProfileName {
    Compact,
    Detailed,
    Complete,
    Custom(String),
}

/// What the overlay shows, and how, under a name (user request,
/// 2026-12-14, which dropped the per-game profiles). Where it sits is kept
/// apart, so switching profiles never moves it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    pub name: ProfileName,
    pub layout: Layout,
}

/// Percentile first: it is the usual definition, and one hitch moves it less.
pub const LOWS: [Lows; 2] = [Lows::Percentile, Lows::AverageOfWorst];

/// `block` and `item` index `layout.blocks[block].items[item]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Language,
    UpdateInterval,
    WindowOpacity,
    TextOpacity,
    GraphOpacity,
    OverlayScale,
    MenuScale,
    Lows,
    MenuKey,
    HideKey,
    Anchor,
    Theme,
    Font,
    Shown { block: usize, item: usize },
    Graph { block: usize, item: usize },
    Size { block: usize, item: usize },
    Color { block: usize, item: usize },
    Title { block: usize },
}

/// Where the overlay sits: its distance from the corner of its monitor
/// nearest to it, so it grows away from that corner when rows are added
/// and a corner stays a corner. In screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    pub right: bool,
    pub bottom: bool,
    pub x: i32,
    pub y: i32,
}

/// Off the monitor's outermost pixels, in the top-left corner.
impl Default for Placement {
    fn default() -> Self {
        Self {
            right: false,
            bottom: false,
            x: 8,
            y: 8,
        }
    }
}

/// Saved as JSON; a field the file lacks, such as one added in a later
/// version, takes its default.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` follows the language of Windows.
    pub language: Option<Language>,
    pub update_interval_ms: u32,
    pub window_opacity: Option<u8>,
    pub text_opacity: u8,
    /// Lines, bars, fills and graphs.
    pub graph_opacity: u8,
    /// One of `OVERLAY_SCALES`.
    pub overlay_scale: u16,
    /// One of `OVERLAY_SCALES`, for the menu.
    pub menu_scale: u16,
    pub overlay_position: Placement,
    pub lows: Lows,
    pub menu_key: Shortcut,
    /// Hides and shows the overlay; F9 by default (user ruling, 2026-12-14),
    /// changeable in General.
    pub hide_key: Shortcut,
    pub anchor: Anchor,
    /// The name of an imported theme; `None` is the built-in one.
    pub theme: Option<String>,
    pub font: FontChoice,
    /// What the overlay shows now. While a profile is in use, changes here
    /// are that profile's, and `save_profile` copies them into it.
    pub layout: Layout,
    pub profiles: Vec<Profile>,
    /// Index in `profiles` of the profile `layout` belongs to; `None` once
    /// that profile was deleted.
    pub profile: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LANGUAGES[0],
            update_interval_ms: UPDATE_INTERVALS_MS[0],
            window_opacity: WINDOW_OPACITIES[0],
            text_opacity: CONTENT_OPACITIES[0],
            graph_opacity: CONTENT_OPACITIES[0],
            overlay_scale: OVERLAY_SCALES[0],
            menu_scale: OVERLAY_SCALES[0],
            overlay_position: Placement::default(),
            lows: LOWS[0],
            menu_key: Shortcut {
                control: false,
                function: 10,
            },
            hide_key: Shortcut {
                control: false,
                function: 9,
            },
            anchor: ANCHORS[0],
            theme: None,
            font: FontChoice::default(),
            layout: Layout::default(),
            profiles: vec![
                Profile {
                    name: ProfileName::Compact,
                    layout: Layout::compact(),
                },
                Profile {
                    name: ProfileName::Detailed,
                    layout: Layout::default(),
                },
                Profile {
                    name: ProfileName::Complete,
                    layout: Layout::complete(),
                },
            ],
            profile: Some(1),
        }
    }
}

impl Settings {
    /// Alpha of the overlay's background: the chosen opacity, else the
    /// theme's.
    pub fn window_alpha(&self, theme: &Theme) -> u8 {
        self.window_opacity
            .map_or(theme.background_alpha, alpha_of_percent)
    }

    pub fn text_alpha(&self) -> u8 {
        alpha_of_percent(self.text_opacity)
    }

    pub fn graph_alpha(&self) -> u8 {
        alpha_of_percent(self.graph_opacity)
    }

    /// Moves `setting` to its next choice, or with `forward` false to the one
    /// before; past either end it wraps around.
    pub fn step(&mut self, setting: Setting, forward: bool) {
        match setting {
            Setting::Language => self.language = step(&LANGUAGES, self.language, forward),
            Setting::UpdateInterval => {
                self.update_interval_ms =
                    step(&UPDATE_INTERVALS_MS, self.update_interval_ms, forward);
            }
            Setting::WindowOpacity => {
                self.window_opacity = step(&WINDOW_OPACITIES, self.window_opacity, forward);
            }
            Setting::TextOpacity => {
                self.text_opacity = step(&CONTENT_OPACITIES, self.text_opacity, forward);
            }
            Setting::GraphOpacity => {
                self.graph_opacity = step(&CONTENT_OPACITIES, self.graph_opacity, forward);
            }
            Setting::OverlayScale => {
                self.overlay_scale = step(&OVERLAY_SCALES, self.overlay_scale, forward);
            }
            Setting::MenuScale => {
                self.menu_scale = step(&OVERLAY_SCALES, self.menu_scale, forward);
            }
            Setting::Lows => self.lows = step(&LOWS, self.lows, forward),
            Setting::MenuKey => self.menu_key = step_key(self.menu_key, self.hide_key, forward),
            Setting::HideKey => self.hide_key = step_key(self.hide_key, self.menu_key, forward),
            Setting::Anchor => self.anchor = step(&ANCHORS, self.anchor, forward),
            // Without the lists the menu has, only the built-in choices.
            Setting::Theme => self.step_theme(&[], forward),
            Setting::Font => self.step_font(&[], forward),
            Setting::Shown { block, item } => self.item(block, item).shown ^= true,
            Setting::Graph { block, item } => {
                let item = self.item(block, item);
                item.graph = step(display::graphs(item.metric), item.graph, forward);
            }
            Setting::Size { block, item } => {
                let item = self.item(block, item);
                item.size = step(display::sizes(item.metric), item.size, forward);
            }
            Setting::Color { block, item } => {
                let item = self.item(block, item);
                item.color = step(&color_choices(), item.color, forward);
            }
            Setting::Title { block } => {
                let block = &mut self.layout.blocks[block];
                block.title = step(&TITLES, block.title, forward);
            }
        }
    }

    /// The built-in theme, then the `imported` ones by name, wrapping.
    pub fn step_theme(&mut self, imported: &[String], forward: bool) {
        let choices: Vec<Option<String>> = [None]
            .into_iter()
            .chain(imported.iter().cloned().map(Some))
            .collect();
        self.theme = step(&choices, self.theme.clone(), forward);
    }

    /// Both Terminus weights, then the `installed` fonts, wrapping; a saved
    /// font that is no longer installed starts again from the first.
    pub fn step_font(&mut self, installed: &[String], forward: bool) {
        let choices: Vec<FontChoice> = [FontChoice::TerminusBold, FontChoice::TerminusNormal]
            .into_iter()
            .chain(installed.iter().cloned().map(FontChoice::Installed))
            .collect();
        self.font = step(&choices, self.font.clone(), forward);
    }

    /// Swaps the block with its neighbour above or below, staying put at the
    /// ends. Returns where the block is now.
    pub fn move_block(&mut self, block: usize, up: bool) -> usize {
        let to = neighbour(block, up, self.layout.blocks.len());
        self.layout.blocks.swap(block, to);
        to
    }

    /// As `move_block`, for an item within its block.
    pub fn move_item(&mut self, block: usize, item: usize, up: bool) -> usize {
        let items = &mut self.layout.blocks[block].items;
        let to = neighbour(item, up, items.len());
        items.swap(item, to);
        to
    }

    /// An empty text brings back the default label.
    pub fn set_label(&mut self, block: usize, item: usize, text: &str) {
        let text = text.trim();
        self.item(block, item).label = (!text.is_empty()).then(|| text.to_string());
    }

    /// Typing a title chooses it; clearing it falls back to the short name.
    pub fn set_custom_title(&mut self, block: usize, text: &str) {
        let block = &mut self.layout.blocks[block];
        block.custom_title = text.trim().to_string();
        block.title = match (block.custom_title.is_empty(), block.title) {
            (false, _) => Title::Custom,
            (true, Title::Custom) => Title::Short,
            (true, title) => title,
        };
    }

    /// A typed `#RRGGBB` sets the value's color and an empty text brings
    /// back the theme's. Anything else changes nothing and returns false.
    pub fn set_color(&mut self, block: usize, item: usize, text: &str) -> bool {
        let color = match text.trim() {
            "" => None,
            hex => match Rgb::from_hex(hex) {
                Some(rgb) => Some(rgb),
                None => return false,
            },
        };
        self.item(block, item).color = color;
        true
    }

    /// A new, empty category at the end; an empty name makes none. Returns
    /// where it is.
    pub fn add_category(&mut self, name: &str) -> Option<usize> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        self.layout.blocks.push(Block {
            component: None,
            title: Title::Custom,
            custom_title: name.to_string(),
            items: Vec::new(),
        });
        Some(self.layout.blocks.len() - 1)
    }

    /// Adds a copy: where the item came from keeps its own.
    pub fn add_item(&mut self, block: usize, item: Item) {
        self.layout.blocks[block].items.push(item);
    }

    /// Any block may go, the default ones too; `Layout::addable` still
    /// offers their metrics.
    pub fn delete_block(&mut self, block: usize) {
        self.layout.blocks.remove(block);
    }

    pub fn delete_item(&mut self, block: usize, item: usize) {
        self.layout.blocks[block].items.remove(item);
    }

    /// Shows what `profile` keeps, after keeping the latest changes in the
    /// one in use.
    pub fn use_profile(&mut self, profile: usize) {
        self.save_profile();
        self.layout = self.profiles[profile].layout.clone();
        self.profile = Some(profile);
    }

    /// Puts the default back in place of a value only a hand-edited file can
    /// hold: a profile that is not there would panic at every save, F0 is no
    /// key and an interval of 0 would redraw without pause.
    pub fn sanitize(&mut self) {
        let defaults = Self::default();
        self.update_interval_ms = listed(
            self.update_interval_ms,
            &UPDATE_INTERVALS_MS,
            defaults.update_interval_ms,
        );
        self.window_opacity = listed(
            self.window_opacity,
            &WINDOW_OPACITIES,
            defaults.window_opacity,
        );
        self.text_opacity = listed(self.text_opacity, &CONTENT_OPACITIES, defaults.text_opacity);
        self.graph_opacity = listed(
            self.graph_opacity,
            &CONTENT_OPACITIES,
            defaults.graph_opacity,
        );
        self.overlay_scale = listed(self.overlay_scale, &OVERLAY_SCALES, defaults.overlay_scale);
        self.menu_scale = listed(self.menu_scale, &OVERLAY_SCALES, defaults.menu_scale);
        let keys_valid = SHORTCUTS.contains(&self.menu_key)
            && SHORTCUTS.contains(&self.hide_key)
            && self.menu_key != self.hide_key;
        if !keys_valid {
            (self.menu_key, self.hide_key) = (defaults.menu_key, defaults.hide_key);
        }
        self.profile = self
            .profile
            .filter(|&profile| profile < self.profiles.len());
    }

    /// Copies what is shown into the profile in use, as before saving the
    /// settings to a file.
    pub fn save_profile(&mut self) {
        if let Some(profile) = self.profile {
            self.profiles[profile].layout = self.layout.clone();
        }
    }

    /// A profile of what is shown now, put in use; an empty name makes none.
    /// Returns where it is.
    pub fn add_profile(&mut self, name: &str) -> Option<usize> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        self.save_profile();
        self.profiles.push(Profile {
            name: ProfileName::Custom(name.to_string()),
            layout: self.layout.clone(),
        });
        self.profile = Some(self.profiles.len() - 1);
        self.profile
    }

    /// An empty name keeps the one it had.
    pub fn rename_profile(&mut self, profile: usize, name: &str) {
        let name = name.trim();
        if !name.is_empty() {
            self.profiles[profile].name = ProfileName::Custom(name.to_string());
        }
    }

    /// Any profile may go, the first three too. Deleting the one in use
    /// leaves what it showed on screen, under no profile.
    pub fn delete_profile(&mut self, profile: usize) {
        self.profiles.remove(profile);
        self.profile = match self.profile {
            Some(used) if used == profile => None,
            Some(used) if used > profile => Some(used - 1),
            used => used,
        };
    }

    fn item(&mut self, block: usize, item: usize) -> &mut Item {
        &mut self.layout.blocks[block].items[item]
    }
}

fn alpha_of_percent(percent: u8) -> u8 {
    (f32::from(percent.min(100)) * 2.55).round() as u8
}

/// The theme's color, then each of `COLORS`.
fn color_choices() -> Vec<Option<Rgb>> {
    std::iter::once(None)
        .chain(COLORS.iter().map(|(_, rgb)| Some(*rgb)))
        .collect()
}

/// `value` when it is one of `list`, else `default`.
fn listed<T: PartialEq + Copy>(value: T, list: &[T], default: T) -> T {
    if list.contains(&value) {
        value
    } else {
        default
    }
}

fn neighbour(index: usize, up: bool, len: usize) -> usize {
    if up {
        index.saturating_sub(1)
    } else {
        (index + 1).min(len - 1)
    }
}

/// The next key that is not `other`, so the two keys never collide.
fn step_key(key: Shortcut, other: Shortcut, forward: bool) -> Shortcut {
    let next = step(&SHORTCUTS, key, forward);
    if next == other {
        step(&SHORTCUTS, next, forward)
    } else {
        next
    }
}

/// The choice after `current`, or before it when not `forward`, wrapping at
/// the ends. A `current` not among the choices gives the first.
fn step<T: Clone + PartialEq>(choices: &[T], current: T, forward: bool) -> T {
    let len = choices.len();
    let index = match choices.iter().position(|c| *c == current) {
        None => 0,
        Some(i) if forward => (i + 1) % len,
        Some(i) => (i + len - 1) % len,
    };
    choices[index].clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_steps_through_both_terminus_weights_then_the_installed_fonts() {
        let installed = ["Cascadia Mono".to_string(), "Consolas".to_string()];
        let mut settings = Settings::default();
        assert_eq!(settings.font, FontChoice::TerminusBold);
        settings.step_font(&installed, true);
        assert_eq!(settings.font, FontChoice::TerminusNormal);
        settings.step_font(&installed, true);
        assert_eq!(settings.font, FontChoice::Installed("Cascadia Mono".into()));
        settings.step_font(&installed, false);
        settings.step_font(&installed, false);
        settings.step_font(&installed, false);
        assert_eq!(settings.font, FontChoice::Installed("Consolas".into()));
        // A saved font no longer installed starts again from the first.
        settings.font = FontChoice::Installed("Gone".into());
        settings.step_font(&installed, true);
        assert_eq!(settings.font, FontChoice::TerminusBold);
    }

    #[test]
    fn the_theme_steps_from_the_built_in_one_through_the_imported_ones() {
        let imported = ["Night".to_string()];
        let mut settings = Settings::default();
        assert_eq!(settings.theme, None);
        settings.step_theme(&imported, true);
        assert_eq!(settings.theme.as_deref(), Some("Night"));
        settings.step_theme(&imported, true);
        assert_eq!(settings.theme, None);
        settings.step(Setting::Theme, true);
        assert_eq!(settings.theme, None);
    }

    #[test]
    fn keys_cycle_through_f1_to_f12_and_never_take_each_other() {
        let mut settings = Settings::default();
        assert_eq!(settings.menu_key.name(), "F10");
        assert_eq!(settings.hide_key.name(), "F9");
        settings.step(Setting::MenuKey, true);
        assert_eq!(settings.menu_key.name(), "F11");
        // Ctrl+F10 forward is Ctrl+F11, the menu key, so the hide key skips it.
        settings.hide_key = Shortcut {
            control: true,
            function: 10,
        };
        settings.menu_key = Shortcut {
            control: true,
            function: 11,
        };
        settings.step(Setting::HideKey, true);
        assert_eq!(settings.hide_key.name(), "Ctrl+F12");
        let names: Vec<String> = SHORTCUTS.iter().map(|key| key.name()).collect();
        assert_eq!((names[0].as_str(), names[23].as_str()), ("F1", "Ctrl+F12"));
    }

    #[test]
    fn the_overlay_follows_the_window_in_focus_unless_asked() {
        let mut settings = Settings::default();
        assert_eq!(settings.anchor, Anchor::Window);
        settings.step(Setting::Anchor, true);
        assert_eq!(settings.anchor, Anchor::Monitor);
    }

    #[test]
    fn three_profiles_come_first_with_the_detailed_one_in_use() {
        let settings = Settings::default();
        let names: Vec<&ProfileName> = settings.profiles.iter().map(|p| &p.name).collect();
        assert_eq!(
            names,
            [
                &ProfileName::Compact,
                &ProfileName::Detailed,
                &ProfileName::Complete
            ]
        );
        assert_eq!(settings.profile, Some(1));
        assert_eq!(settings.layout, Layout::default());
        assert_eq!(settings.profiles[0].layout, Layout::compact());
    }

    #[test]
    fn a_profile_keeps_the_changes_made_while_in_use() {
        let mut settings = Settings::default();
        settings.delete_block(1);
        settings.use_profile(0);
        assert_eq!(settings.layout, Layout::compact());
        settings.use_profile(1);
        assert_eq!(
            settings.layout.blocks.len(),
            Layout::default().blocks.len() - 1
        );
        settings.save_profile();
        assert_eq!(settings.profiles[1].layout, settings.layout);
    }

    #[test]
    fn a_new_profile_starts_from_what_is_shown_and_any_can_go() {
        let mut settings = Settings::default();
        settings.use_profile(0);
        assert_eq!(settings.add_profile("  "), None);
        assert_eq!(settings.add_profile(" Mine "), Some(3));
        assert_eq!(
            settings.profiles[3].name,
            ProfileName::Custom("Mine".into())
        );
        assert_eq!(settings.profiles[3].layout, Layout::compact());
        assert_eq!(settings.profile, Some(3));
        // Deleting one before the one in use keeps it in use.
        settings.delete_profile(1);
        assert_eq!(settings.profile, Some(2));
        // Deleting the one in use leaves what it showed, under no profile.
        settings.delete_profile(2);
        assert_eq!(settings.profile, None);
        assert_eq!(settings.layout, Layout::compact());
        settings.rename_profile(0, "Tiny");
        settings.rename_profile(0, " ");
        assert_eq!(
            settings.profiles[0].name,
            ProfileName::Custom("Tiny".into())
        );
    }
    use crate::display::{Graph, Size};
    use crate::reading::{Component, Kind, Metric};
    use crate::theme::Theme;

    #[test]
    fn window_opacity_starts_at_the_theme_and_cycles_in_steps() {
        let mut settings = Settings::default();
        let theme = Theme::default();
        assert_eq!(settings.window_alpha(&theme), theme.background_alpha);
        settings.step(Setting::WindowOpacity, true);
        assert_eq!(settings.window_alpha(&theme), 255);
        settings.step(Setting::WindowOpacity, true);
        assert_eq!(settings.window_opacity, Some(90));
        assert_eq!(settings.window_alpha(&theme), 230);
        for _ in 2..WINDOW_OPACITIES.len() - 1 {
            settings.step(Setting::WindowOpacity, true);
        }
        assert_eq!(settings.window_alpha(&theme), 0);
        settings.step(Setting::WindowOpacity, true);
        assert_eq!(settings.window_opacity, None);
    }

    #[test]
    fn overlay_scale_starts_at_100_and_cycles_through_the_terminus_sizes() {
        let mut settings = Settings::default();
        assert_eq!(settings.overlay_scale, 100);
        let scales: Vec<u16> = (0..4)
            .map(|_| {
                settings.step(Setting::OverlayScale, true);
                settings.overlay_scale
            })
            .collect();
        assert_eq!(scales, [125, 150, 200, 100]);
        settings.step(Setting::OverlayScale, false);
        assert_eq!(settings.overlay_scale, 200);
    }

    #[test]
    fn menu_scale_cycles_apart_from_the_overlay() {
        let mut settings = Settings::default();
        assert_eq!(settings.menu_scale, 100);
        settings.step(Setting::MenuScale, true);
        settings.step(Setting::MenuScale, true);
        assert_eq!((settings.menu_scale, settings.overlay_scale), (150, 100));
    }

    #[test]
    fn the_overlay_starts_in_the_top_left_corner() {
        let position = Settings::default().overlay_position;
        assert_eq!(
            position,
            Placement {
                right: false,
                bottom: false,
                x: 8,
                y: 8
            }
        );
    }

    #[test]
    fn lows_start_as_percentiles_and_cycle_to_the_average() {
        let mut settings = Settings::default();
        assert_eq!(settings.lows, Lows::Percentile);
        settings.step(Setting::Lows, true);
        assert_eq!(settings.lows, Lows::AverageOfWorst);
        settings.step(Setting::Lows, true);
        assert_eq!(settings.lows, Lows::Percentile);
    }

    #[test]
    fn text_and_graph_opacities_cycle_apart_down_to_a_readable_floor() {
        let mut settings = Settings::default();
        assert_eq!((settings.text_alpha(), settings.graph_alpha()), (255, 255));
        settings.step(Setting::TextOpacity, true);
        assert_eq!((settings.text_opacity, settings.graph_opacity), (90, 100));
        assert_eq!(settings.text_alpha(), 230);
        settings.step(Setting::GraphOpacity, true);
        settings.step(Setting::GraphOpacity, true);
        assert_eq!((settings.text_opacity, settings.graph_opacity), (90, 80));
        assert_eq!(settings.graph_alpha(), 204);
        for _ in 1..CONTENT_OPACITIES.len() {
            settings.step(Setting::TextOpacity, true);
        }
        assert_eq!(settings.text_opacity, 100);
        assert!(CONTENT_OPACITIES.iter().all(|percent| *percent >= 20));
    }

    #[test]
    fn choices_wrap_around() {
        let mut settings = Settings::default();
        let languages: Vec<Option<Language>> = (0..5)
            .map(|_| {
                settings.step(Setting::Language, true);
                settings.language
            })
            .collect();
        assert_eq!(
            languages,
            LANGUAGES[1..]
                .iter()
                .chain(&LANGUAGES[..1])
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(Settings::default().language, None);

        let intervals: Vec<u32> = (0..3)
            .map(|_| {
                settings.step(Setting::UpdateInterval, true);
                settings.update_interval_ms
            })
            .collect();
        assert_eq!(intervals, vec![500, 250, 1000]);
    }

    #[test]
    fn stepping_back_goes_the_other_way_and_wraps_too() {
        let mut settings = Settings::default();
        settings.step(Setting::Language, false);
        assert_eq!(settings.language, LANGUAGES[LANGUAGES.len() - 1]);
        settings.step(Setting::Language, true);
        assert_eq!(settings.language, None);
        settings.step(Setting::UpdateInterval, false);
        assert_eq!(settings.update_interval_ms, 250);
        let shown = Setting::Shown { block: 1, item: 0 };
        settings.step(shown, false);
        assert!(!settings.layout.blocks[1].items[0].shown);
    }

    #[test]
    fn an_item_toggles_alone() {
        let mut settings = Settings::default();
        let gpu_temperature = Setting::Shown { block: 2, item: 1 };
        settings.step(gpu_temperature, true);
        let default = Settings::default();
        let changed = settings
            .layout
            .blocks
            .iter()
            .zip(&default.layout.blocks)
            .flat_map(|(now, before)| now.items.iter().zip(&before.items))
            .filter(|(now, before)| now.shown != before.shown)
            .count();
        assert_eq!(changed, 1);
        assert!(!settings.layout.blocks[2].items[1].shown);
        settings.step(gpu_temperature, true);
        assert_eq!(settings.layout, Settings::default().layout);
    }

    #[test]
    fn graph_size_color_and_title_cycle_through_their_choices() {
        let mut settings = Settings::default();
        let (block, item) = (2, 0);
        let gpu_usage = |s: &Settings| s.layout.blocks[block].items[item].clone();
        let graphs: Vec<Graph> = (0..5)
            .map(|_| {
                settings.step(Setting::Graph { block, item }, true);
                gpu_usage(&settings).graph
            })
            .collect();
        assert_eq!(
            graphs,
            [
                Graph::UsageFill,
                Graph::Bars,
                Graph::Line,
                Graph::None,
                Graph::UsageLine
            ]
        );
        settings.step(Setting::Size { block, item }, true);
        assert_eq!(gpu_usage(&settings).size, Size::Normal);
        settings.step(Setting::Size { block: 0, item: 0 }, true);
        assert_eq!(settings.layout.blocks[0].items[0].size, Size::Normal);
        let colors: Vec<Option<Rgb>> = (0..=COLORS.len())
            .map(|_| {
                settings.step(Setting::Color { block, item }, true);
                gpu_usage(&settings).color
            })
            .collect();
        assert_eq!(colors[0], Some(COLORS[0].1));
        assert_eq!(colors[COLORS.len()], None);
        settings.step(Setting::Title { block }, true);
        assert_eq!(settings.layout.blocks[block].title, Title::Name);
    }

    #[test]
    fn blocks_and_items_move_one_step_and_stop_at_the_ends() {
        let mut settings = Settings::default();
        let kinds = |s: &Settings| -> Vec<Kind> {
            s.layout
                .blocks
                .iter()
                .map(|b| b.component.unwrap().kind)
                .collect()
        };
        assert_eq!(settings.move_block(1, false), 2);
        assert_eq!(
            kinds(&settings),
            [
                Kind::Frames,
                Kind::Gpu,
                Kind::Cpu,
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
        assert_eq!(settings.move_block(0, true), 0);
        assert_eq!(settings.move_block(11, false), 11);
        let metrics = |s: &Settings| -> Vec<Metric> {
            s.layout.blocks[2].items[..3]
                .iter()
                .map(|i| i.metric)
                .collect()
        };
        assert_eq!(settings.move_item(2, 1, true), 0);
        let moved = [Metric::Temperature, Metric::Usage, Metric::ThreadUsage];
        assert_eq!(metrics(&settings), moved);
        assert_eq!(settings.move_item(2, 0, true), 0);
        assert_eq!(metrics(&settings), moved);
    }

    #[test]
    fn typed_texts_set_and_clear_labels_and_titles() {
        let mut settings = Settings::default();
        settings.set_label(1, 1, "  Temp ");
        assert_eq!(
            settings.layout.blocks[1].items[1].label.as_deref(),
            Some("Temp")
        );
        settings.set_label(1, 1, " ");
        assert_eq!(settings.layout.blocks[1].items[1].label, None);

        settings.set_custom_title(2, "GPU1");
        assert_eq!(settings.layout.blocks[2].title, Title::Custom);
        for _ in TITLES {
            settings.step(Setting::Title { block: 2 }, true);
        }
        assert_eq!(settings.layout.blocks[2].title, Title::Custom);
        assert_eq!(settings.layout.blocks[2].custom_title, "GPU1");
        settings.set_custom_title(2, "");
        assert_eq!(settings.layout.blocks[2].title, Title::Short);
        settings.step(Setting::Title { block: 3 }, true);
        settings.set_custom_title(3, "");
        assert_eq!(settings.layout.blocks[3].title, Title::Name);
    }

    #[test]
    fn typed_hex_sets_a_color_empty_clears_it_and_anything_else_is_refused() {
        let mut settings = Settings::default();
        assert!(settings.set_color(1, 0, " #102030 "));
        assert_eq!(
            settings.layout.blocks[1].items[0].color,
            Some(Rgb(0x10, 0x20, 0x30))
        );
        assert!(!settings.set_color(1, 0, "#1020"));
        assert_eq!(
            settings.layout.blocks[1].items[0].color,
            Some(Rgb(0x10, 0x20, 0x30))
        );
        assert!(settings.set_color(1, 0, ""));
        assert_eq!(settings.layout.blocks[1].items[0].color, None);
    }

    #[test]
    fn categories_are_made_filled_and_deleted_and_so_is_any_block() {
        let mut settings = Settings::default();
        assert_eq!(settings.add_category("  "), None);
        assert_eq!(settings.add_category(" Temps "), Some(12));
        let category = &settings.layout.blocks[12];
        assert_eq!((category.component, category.title), (None, Title::Custom));
        assert_eq!(category.custom_title, "Temps");

        let gpu_temperature = settings.layout.blocks[2].items[1].clone();
        settings.add_item(12, gpu_temperature.clone());
        assert_eq!(
            settings.layout.blocks[12].items,
            std::slice::from_ref(&gpu_temperature)
        );
        assert_eq!(settings.layout.blocks[2].items[1], gpu_temperature);

        settings.delete_item(2, 1);
        assert_eq!(
            settings.layout.blocks[2].items.len(),
            2 + display::GPU_EXTRAS.len()
        );
        settings.delete_block(0);
        assert_eq!(settings.layout.blocks.len(), 12);
        assert_eq!(
            settings.layout.blocks[0].component,
            Some(Component::first(Kind::Cpu))
        );
    }
}
