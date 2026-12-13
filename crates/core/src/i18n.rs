//! User-facing text, one JSON file per language under `locales/`.

use std::collections::HashMap;

const EN: &str = include_str!("../locales/en.json");
const PT_BR: &str = include_str!("../locales/pt-BR.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    PtBr,
}

/// The text of one language, looked up by key.
pub struct Texts {
    map: HashMap<String, String>,
}

impl Texts {
    pub fn load(language: Language) -> Self {
        let source = match language {
            Language::En => EN,
            Language::PtBr => PT_BR,
        };
        let map = serde_json::from_str(source).expect("embedded locale file is valid JSON");
        Self { map }
    }

    /// A missing key returns the key itself: visible on screen, never fatal.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.map.get(key).map_or(key, String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(source: &str) -> Vec<String> {
        let map: HashMap<String, String> = serde_json::from_str(source).unwrap();
        let mut keys: Vec<String> = map.into_keys().collect();
        keys.sort();
        keys
    }

    fn placeholders(text: &str) -> Vec<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|s| s.split('}').next())
            .collect()
    }

    #[test]
    fn languages_have_the_same_keys() {
        assert_eq!(keys(EN), keys(PT_BR));
    }

    #[test]
    fn languages_have_the_same_placeholders() {
        let en = Texts::load(Language::En);
        let pt = Texts::load(Language::PtBr);
        for key in keys(EN) {
            assert_eq!(
                placeholders(en.get(&key)),
                placeholders(pt.get(&key)),
                "{key}"
            );
        }
    }

    #[test]
    fn looks_up_by_language() {
        assert_eq!(
            Texts::load(Language::PtBr).get("overlay.low_01"),
            "0,1% low"
        );
        assert_eq!(Texts::load(Language::En).get("overlay.low_01"), "0.1% low");
    }

    #[test]
    fn missing_key_returns_the_key() {
        assert_eq!(Texts::load(Language::En).get("no.such.key"), "no.such.key");
    }
}
