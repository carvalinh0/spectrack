//! User-facing text, one JSON file per language under `locales/`. English is
//! the project's base language; the others are translations of it.

use std::collections::HashMap;
use std::sync::OnceLock;

const EN: &str = include_str!("../locales/en.json");
const PT_BR: &str = include_str!("../locales/pt-BR.json");
const ZH_CN: &str = include_str!("../locales/zh-CN.json");
const ZH_TW: &str = include_str!("../locales/zh-TW.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Language {
    En,
    PtBr,
    /// Simplified Chinese.
    ZhCn,
    /// Traditional Chinese.
    ZhTw,
}

impl Language {
    /// The language for a Windows UI language name such as `pt-BR` or
    /// `zh-Hant-TW`: Portuguese and Chinese of any region map to the closest
    /// translation, anything else to English.
    pub fn from_locale_name(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let traditional = ["zh-tw", "zh-hk", "zh-mo", "zh-hant"];
        if name == "pt" || name.starts_with("pt-") {
            Language::PtBr
        } else if traditional.iter().any(|prefix| name.starts_with(prefix)) {
            Language::ZhTw
        } else if name == "zh" || name.starts_with("zh-") {
            Language::ZhCn
        } else {
            Language::En
        }
    }

    /// The locale file's name, also used in text keys such as
    /// `language.pt-BR`.
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::PtBr => "pt-BR",
            Language::ZhCn => "zh-CN",
            Language::ZhTw => "zh-TW",
        }
    }
}

/// Each language's file, parsed the first time it is asked for: the app
/// asks at every frame, and parsing the JSON each time cost a 30 KB parse
/// 60 times a second (review, 2026-12-14).
static PARSED: [OnceLock<HashMap<String, String>>; 4] = [
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
];

/// The text of one language, looked up by key.
#[derive(Clone, Copy)]
pub struct Texts {
    map: &'static HashMap<String, String>,
}

impl Texts {
    pub fn load(language: Language) -> Self {
        let (index, source) = match language {
            Language::En => (0, EN),
            Language::PtBr => (1, PT_BR),
            Language::ZhCn => (2, ZH_CN),
            Language::ZhTw => (3, ZH_TW),
        };
        let map = PARSED[index].get_or_init(|| {
            serde_json::from_str(source).expect("embedded locale file is valid JSON")
        });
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

    #[test]
    fn a_language_is_parsed_once() {
        let (first, again) = (Texts::load(Language::PtBr), Texts::load(Language::PtBr));
        assert!(std::ptr::eq(first.map, again.map));
        assert!(!std::ptr::eq(first.map, Texts::load(Language::En).map));
    }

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

    const TRANSLATIONS: [(Language, &str); 3] = [
        (Language::PtBr, PT_BR),
        (Language::ZhCn, ZH_CN),
        (Language::ZhTw, ZH_TW),
    ];

    #[test]
    fn languages_have_the_same_keys() {
        for (language, source) in TRANSLATIONS {
            assert_eq!(keys(EN), keys(source), "{language:?}");
        }
    }

    #[test]
    fn languages_have_the_same_placeholders() {
        let en = Texts::load(Language::En);
        for (language, _) in TRANSLATIONS {
            let other = Texts::load(language);
            for key in keys(EN) {
                let (expected, found) = (placeholders(en.get(&key)), placeholders(other.get(&key)));
                assert_eq!(expected, found, "{language:?} {key}");
            }
        }
    }

    #[test]
    fn looks_up_by_language() {
        let low = |language| Texts::load(language).get("overlay.low_01").to_string();
        assert_eq!(low(Language::En), "0.1% low");
        assert_eq!(low(Language::PtBr), "0,1% low");
        assert_eq!(low(Language::ZhCn), "0.1%低帧");
        assert_eq!(low(Language::ZhTw), "0.1%低幀");
    }

    #[test]
    fn windows_language_names_map_to_the_closest_translation() {
        let cases = [
            ("pt-BR", Language::PtBr),
            ("pt-PT", Language::PtBr),
            ("zh-CN", Language::ZhCn),
            ("zh-SG", Language::ZhCn),
            ("zh-Hans-CN", Language::ZhCn),
            ("zh-TW", Language::ZhTw),
            ("zh-HK", Language::ZhTw),
            ("zh-Hant-TW", Language::ZhTw),
            ("en-US", Language::En),
            ("de-DE", Language::En),
            ("ptx", Language::En),
            ("", Language::En),
        ];
        for (name, language) in cases {
            assert_eq!(Language::from_locale_name(name), language, "{name}");
        }
    }

    #[test]
    fn missing_key_returns_the_key() {
        assert_eq!(Texts::load(Language::En).get("no.such.key"), "no.such.key");
    }
}
