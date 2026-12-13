//! What the user changes in the settings menu. Each setting moves through a
//! fixed list of choices, so the menu needs only "next" and a bad value
//! cannot be entered.

use crate::display::Layout;
use crate::i18n::Language;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Language,
    UpdateInterval,
    /// Shows or hides `layout.blocks[block].items[item]`.
    Item {
        block: usize,
        item: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// `None` follows the language of Windows.
    pub language: Option<Language>,
    pub update_interval_ms: u32,
    pub layout: Layout,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LANGUAGES[0],
            update_interval_ms: UPDATE_INTERVALS_MS[0],
            layout: Layout::default(),
        }
    }
}

impl Settings {
    /// Moves `setting` to its next choice, back to the first after the last.
    pub fn cycle(&mut self, setting: Setting) {
        match setting {
            Setting::Language => self.language = next(&LANGUAGES, self.language),
            Setting::UpdateInterval => {
                self.update_interval_ms = next(&UPDATE_INTERVALS_MS, self.update_interval_ms);
            }
            Setting::Item { block, item } => {
                self.layout.blocks[block].items[item].shown ^= true;
            }
        }
    }
}

/// The choice after `current`; the first when `current` is the last.
fn next<T: Copy + PartialEq>(choices: &[T], current: T) -> T {
    let index = choices
        .iter()
        .position(|c| *c == current)
        .map_or(0, |i| i + 1);
    choices[index % choices.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_wrap_around() {
        let mut settings = Settings::default();
        let languages: Vec<Option<Language>> = (0..5)
            .map(|_| {
                settings.cycle(Setting::Language);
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
                settings.cycle(Setting::UpdateInterval);
                settings.update_interval_ms
            })
            .collect();
        assert_eq!(intervals, vec![500, 250, 1000]);
    }

    #[test]
    fn an_item_toggles_alone() {
        let mut settings = Settings::default();
        let gpu_temperature = Setting::Item { block: 2, item: 1 };
        settings.cycle(gpu_temperature);
        let hidden: Vec<bool> = settings
            .layout
            .blocks
            .iter()
            .flat_map(|b| b.items.iter().map(|i| !i.shown))
            .collect();
        assert_eq!(hidden.iter().filter(|h| **h).count(), 1);
        assert!(!settings.layout.blocks[2].items[1].shown);
        settings.cycle(gpu_temperature);
        assert_eq!(settings.layout, Settings::default().layout);
    }
}
