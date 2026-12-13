//! What the user changes in the settings menu. Each setting moves through a
//! fixed list of choices, so the menu needs only "next" and a bad value
//! cannot be entered.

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
    Graph,
    Lows,
    Cpu,
    Gpu,
    Ram,
    Vram,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// `None` follows the language of Windows.
    pub language: Option<Language>,
    pub update_interval_ms: u32,
    pub sections: Sections,
}

/// Overlay sections the user can hide. FPS and frame time always show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    pub graph: bool,
    pub lows: bool,
    pub cpu: bool,
    pub gpu: bool,
    pub ram: bool,
    pub vram: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LANGUAGES[0],
            update_interval_ms: UPDATE_INTERVALS_MS[0],
            sections: Sections {
                graph: true,
                lows: true,
                cpu: true,
                gpu: true,
                ram: true,
                vram: true,
            },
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
            Setting::Graph => self.sections.graph ^= true,
            Setting::Lows => self.sections.lows ^= true,
            Setting::Cpu => self.sections.cpu ^= true,
            Setting::Gpu => self.sections.gpu ^= true,
            Setting::Ram => self.sections.ram ^= true,
            Setting::Vram => self.sections.vram ^= true,
        }
    }
}

impl Sections {
    /// Whether the section a setting controls is shown; `None` for settings
    /// that are not sections.
    pub fn get(&self, setting: Setting) -> Option<bool> {
        match setting {
            Setting::Graph => Some(self.graph),
            Setting::Lows => Some(self.lows),
            Setting::Cpu => Some(self.cpu),
            Setting::Gpu => Some(self.gpu),
            Setting::Ram => Some(self.ram),
            Setting::Vram => Some(self.vram),
            Setting::Language | Setting::UpdateInterval => None,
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
    fn a_section_toggles_alone() {
        let mut settings = Settings::default();
        settings.cycle(Setting::Gpu);
        assert_eq!(settings.sections.get(Setting::Gpu), Some(false));
        assert_eq!(settings.sections.get(Setting::Cpu), Some(true));
        settings.cycle(Setting::Gpu);
        assert_eq!(settings.sections, Settings::default().sections);
    }
}
