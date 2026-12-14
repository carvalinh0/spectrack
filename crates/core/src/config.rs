//! What Spectrack keeps between runs, one JSON file the app reads at start
//! and writes after a change: the settings, profiles included. A field the
//! file lacks takes its default and one it has but this version does not
//! know is ignored, so a file from another version still loads.

use crate::settings::Settings;

/// Written in the file, for a later version that has to convert it.
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub settings: Settings,
}

impl Config {
    /// The file's text as a config, or why it could not be read.
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    /// The text to save, with the latest changes of the profile in use
    /// kept in it.
    pub fn to_json(&self) -> String {
        let mut saved = self.clone();
        saved.settings.save_profile();
        saved.version = VERSION;
        serde_json::to_string_pretty(&saved).expect("a config is plain data")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Setting;

    #[test]
    fn a_saved_config_reads_back_the_same() {
        let mut config = Config::default();
        config.settings.step(Setting::OverlayScale, true);
        let read = Config::parse(&config.to_json()).unwrap();
        assert_eq!(read.settings, config.settings);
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
    fn the_profile_in_use_is_saved_with_its_latest_changes() {
        let mut config = Config::default();
        config.settings.delete_block(1);
        let read = Config::parse(&config.to_json()).unwrap();
        assert_eq!(read.settings.profiles[1].layout, config.settings.layout);
    }
}
