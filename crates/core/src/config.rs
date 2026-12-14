//! What Spectrack keeps between runs, one JSON file the app reads at start
//! and writes after a change: the settings, the user's game lists and a
//! profile per game. A field the file lacks takes its default and one it
//! has but this version does not know is ignored, so a file from another
//! version still loads.

use crate::display::Layout;
use crate::settings::{Placement, Settings};
use std::collections::{BTreeMap, BTreeSet};

/// Written in the file, for a later version that has to convert it.
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub settings: Settings,
    /// Executable names, in lowercase, the user marked as games.
    pub games: BTreeSet<String>,
    /// Executable names, in lowercase, the user marked as not games.
    pub not_games: BTreeSet<String>,
    /// By executable name, in lowercase.
    pub profiles: BTreeMap<String, Profile>,
    /// The game whose profile `settings` holds now, and the settings' own
    /// layout and position while it does.
    #[serde(skip)]
    active: Option<(String, Profile)>,
}

/// What a game's profile keeps apart: what is shown, and where (task.md,
/// "Aba Jogo").
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    pub layout: Layout,
    pub position: Placement,
}

impl Config {
    /// The file's text as a config, or why it could not be read.
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    /// The text to save: the settings' own layout and position, whatever
    /// profile is in use, and that profile with its latest changes.
    pub fn to_json(&self) -> String {
        let mut saved = self.clone();
        saved.focus(None);
        saved.version = VERSION;
        serde_json::to_string_pretty(&saved).expect("a config is plain data")
    }

    /// Puts the layout and position in use for `game`: its profile's if it
    /// has one, else the settings' own. What was in use goes back to where
    /// it came from first, so changes made meanwhile are kept.
    pub fn focus(&mut self, game: Option<&str>) {
        let wanted = game.filter(|game| self.profiles.contains_key(*game));
        if self.active.as_ref().map(|(name, _)| name.as_str()) == wanted {
            return;
        }
        let current = self.current();
        let own = match self.active.take() {
            Some((name, own)) => {
                self.profiles.insert(name, current);
                own
            }
            None => current,
        };
        let next = match wanted {
            Some(name) => {
                let profile = self.profiles[name].clone();
                self.active = Some((name.to_string(), own));
                profile
            }
            None => own,
        };
        self.settings.layout = next.layout;
        self.settings.overlay_position = next.position;
    }

    /// Gives `game` a profile, starting from what is shown now, or takes
    /// it away and goes back to the settings' own.
    pub fn set_profile(&mut self, game: &str, on: bool) {
        if on {
            let current = self.current();
            self.profiles.entry(game.to_string()).or_insert(current);
            self.focus(Some(game));
        } else {
            self.focus(None);
            self.profiles.remove(game);
        }
    }

    fn current(&self) -> Profile {
        Profile {
            layout: self.settings.layout.clone(),
            position: self.settings.overlay_position,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Setting;

    fn moved(x: i32) -> Placement {
        Placement {
            x,
            ..Placement::default()
        }
    }

    #[test]
    fn a_saved_config_reads_back_the_same() {
        let mut config = Config::default();
        config.settings.step(Setting::OverlayScale, true);
        config.games.insert("game.exe".into());
        let read = Config::parse(&config.to_json()).unwrap();
        assert_eq!(read.settings, config.settings);
        assert_eq!(read.games, config.games);
        assert_eq!(read.version, VERSION);
    }

    #[test]
    fn missing_fields_take_defaults_and_unknown_ones_are_ignored() {
        let read = Config::parse(r#"{"settings": {"menu_scale": 150, "later": 1}}"#).unwrap();
        assert_eq!(read.settings.menu_scale, 150);
        assert_eq!(read.settings.overlay_scale, 100);
        assert!(Config::parse("{not json").is_err());
    }

    #[test]
    fn a_profile_keeps_its_own_position_and_the_rest_keep_theirs() {
        let mut config = Config::default();
        config.settings.overlay_position = moved(100);
        config.set_profile("game.exe", true);
        config.settings.overlay_position = moved(500);
        config.focus(Some("other.exe"));
        assert_eq!(config.settings.overlay_position, moved(100));
        config.focus(Some("game.exe"));
        assert_eq!(config.settings.overlay_position, moved(500));
        // Saved while the profile is in use, both are kept apart.
        let read = Config::parse(&config.to_json()).unwrap();
        assert_eq!(read.settings.overlay_position, moved(100));
        assert_eq!(read.profiles["game.exe"].position, moved(500));
    }

    #[test]
    fn taking_a_profile_away_goes_back_to_the_settings_own() {
        let mut config = Config::default();
        config.set_profile("game.exe", true);
        config.settings.overlay_position = moved(500);
        config.set_profile("game.exe", false);
        assert_eq!(config.settings.overlay_position, Placement::default());
        assert!(config.profiles.is_empty());
    }
}
