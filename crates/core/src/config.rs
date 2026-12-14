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
        let mut config: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        config.settings.sanitize();
        Ok(config)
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
    fn values_a_hand_edit_put_out_of_range_take_their_defaults() {
        let text = r#"{"settings": {"profile": 9, "update_interval_ms": 0,
            "overlay_scale": 175, "menu_scale": 0, "text_opacity": 5,
            "graph_opacity": 101, "window_opacity": 33,
            "menu_key": {"control": false, "function": 0},
            "hide_key": {"control": true, "function": 13}}}"#;
        let read = Config::parse(text).unwrap().settings;
        let defaults = Settings::default();
        assert_eq!(read.profile, None);
        assert_eq!(read.update_interval_ms, defaults.update_interval_ms);
        assert_eq!(
            (read.overlay_scale, read.menu_scale),
            (defaults.overlay_scale, defaults.menu_scale)
        );
        assert_eq!(
            (read.text_opacity, read.graph_opacity, read.window_opacity),
            (
                defaults.text_opacity,
                defaults.graph_opacity,
                defaults.window_opacity
            )
        );
        assert_eq!(
            (read.menu_key, read.hide_key),
            (defaults.menu_key, defaults.hide_key)
        );
        Config {
            settings: read,
            ..Config::default()
        }
        .to_json();
    }

    #[test]
    fn two_keys_saved_the_same_take_the_defaults() {
        let text = r#"{"settings": {"menu_key": {"control": false, "function": 9},
            "hide_key": {"control": false, "function": 9}}}"#;
        let read = Config::parse(text).unwrap().settings;
        assert_ne!(read.menu_key, read.hide_key);
    }

    #[test]
    fn the_profile_in_use_is_saved_with_its_latest_changes() {
        let mut config = Config::default();
        config.settings.delete_block(1);
        let read = Config::parse(&config.to_json()).unwrap();
        assert_eq!(read.settings.profiles[1].layout, config.settings.layout);
    }
}
