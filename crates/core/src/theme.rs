//! Appearance only. Defaults are sampled from `infos.png` (overlay) and
//! `configurações.png` (menu) at the repository root, the approved references.

/// Saved as `#RRGGBB`, the form typed in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub u8, pub u8, pub u8);

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::from_hex(&text).ok_or_else(|| format!("not a #RRGGBB color: {text}"))
    }
}

impl From<Rgb> for String {
    fn from(rgb: Rgb) -> Self {
        rgb.hex()
    }
}

impl Rgb {
    /// `#RRGGBB` or `RRGGBB`, in either case; anything else is `None`.
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        // from_str_radix would also take a leading '+'.
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
        Some(Self(channel(0)?, channel(2)?, channel(4)?))
    }

    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Rgb,
    /// 0 is invisible, 255 is opaque.
    pub background_alpha: u8,
    pub text: Rgb,
    pub strong: Rgb,
    pub value: Rgb,
    pub frame_generation: Rgb,
    pub graph: Rgb,
    pub track: Rgb,
    pub cpu: Rgb,
    pub gpu: Rgb,
    pub ram: Rgb,
    pub vram_game: Rgb,
    pub vram_other: Rgb,
    pub menu_header: Rgb,
    pub selection: Rgb,
    pub separator: Rgb,
    /// The menu line that says when a change takes effect.
    pub note: Rgb,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: Rgb(0x12, 0x1A, 0x22),
            background_alpha: 230,
            text: Rgb(0xA0, 0xAC, 0xB4),
            strong: Rgb(0xE6, 0xE9, 0xEA),
            value: Rgb(0xB4, 0xE2, 0xF5),
            frame_generation: Rgb(0xAF, 0xE1, 0xC0),
            graph: Rgb(0xA8, 0xDF, 0xF5),
            track: Rgb(0x38, 0x40, 0x50),
            cpu: Rgb(0xFF, 0xB0, 0x70),
            gpu: Rgb(0x9F, 0xEA, 0xB3),
            ram: Rgb(0xCE, 0xA2, 0xFF),
            vram_game: Rgb(0x7D, 0xBC, 0xFF),
            vram_other: Rgb(0xF3, 0xE7, 0x9C),
            menu_header: Rgb(0x27, 0x32, 0x40),
            selection: Rgb(0x23, 0x42, 0x6E),
            separator: Rgb(0x28, 0x36, 0x3B),
            note: Rgb(0xC5, 0xEA, 0xD4),
        }
    }
}

/// The theme format this build writes and fully reads. A theme of a later
/// version is still read, as far as its fields are known here.
pub const THEME_VERSION: u64 = 1;

/// Reaches one color of a theme.
type ColorField = fn(&mut Theme) -> &mut Rgb;

/// The colors a theme file may set, by their name in the file.
const COLORS: [(&str, ColorField); 16] = [
    ("background", |t| &mut t.background),
    ("text", |t| &mut t.text),
    ("strong", |t| &mut t.strong),
    ("value", |t| &mut t.value),
    ("frame_generation", |t| &mut t.frame_generation),
    ("graph", |t| &mut t.graph),
    ("track", |t| &mut t.track),
    ("cpu", |t| &mut t.cpu),
    ("gpu", |t| &mut t.gpu),
    ("ram", |t| &mut t.ram),
    ("vram_game", |t| &mut t.vram_game),
    ("vram_other", |t| &mut t.vram_other),
    ("menu_header", |t| &mut t.menu_header),
    ("selection", |t| &mut t.selection),
    ("separator", |t| &mut t.separator),
    ("note", |t| &mut t.note),
];

/// A theme as read from its JSON file: a flat object with `version`, an
/// optional `name`, `background_alpha` (0 to 255) and colors as `#RRGGBB`.
/// What it leaves out stays as in the default theme.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeFile {
    pub name: Option<String>,
    pub version: u64,
    pub theme: Theme,
    /// Fields unknown to this version or with a value it cannot use, in
    /// alphabetical order, for the message that names them.
    pub ignored: Vec<String>,
}

impl ThemeFile {
    /// Fails only when the text is not a JSON object with a `version` of 1
    /// or more; a field it cannot use is ignored and named instead, so a
    /// theme from a later version still applies what it can.
    pub fn parse(text: &str) -> Result<Self, String> {
        let serde_json::Value::Object(fields) =
            serde_json::from_str(text).map_err(|error| error.to_string())?
        else {
            return Err("a theme is a JSON object".to_string());
        };
        let version = fields
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .filter(|&version| version >= 1)
            .ok_or("a theme needs a version of 1 or more")?;
        let mut file = Self {
            name: None,
            version,
            theme: Theme::default(),
            ignored: Vec::new(),
        };
        for (field, value) in fields.iter().filter(|(field, _)| *field != "version") {
            if !file.apply(field, value) {
                file.ignored.push(field.clone());
            }
        }
        Ok(file)
    }

    /// Whether `field` is known and `value` fits it.
    fn apply(&mut self, field: &str, value: &serde_json::Value) -> bool {
        match field {
            "name" => value
                .as_str()
                .map(|name| self.name = Some(name.to_string()))
                .is_some(),
            "background_alpha" => value
                .as_u64()
                .and_then(|alpha| u8::try_from(alpha).ok())
                .map(|alpha| self.theme.background_alpha = alpha)
                .is_some(),
            _ => COLORS
                .iter()
                .find(|(name, _)| *name == field)
                .zip(value.as_str().and_then(Rgb::from_hex))
                .map(|((_, color), rgb)| *color(&mut self.theme) = rgb)
                .is_some(),
        }
    }
}

/// The largest theme read from a file or downloaded. A theme with every
/// field is under 1 KiB of JSON; the limit leaves room for formatting and
/// stops a wrong link from pulling a large file.
pub const THEME_SIZE_LIMIT: u64 = 64 * 1024;

/// Where a theme to import comes from, as typed or pasted in the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeSource {
    File(String),
    /// HTTPS, the only request Spectrack makes (AGENTS.md, Network).
    Link(String),
    /// A plain HTTP link, refused.
    Insecure,
}

impl ThemeSource {
    /// Quotes around a path, as Explorer's "Copy as path" adds, are
    /// dropped. A GitHub file page (`github.com/OWNER/REPO/blob/...`) becomes
    /// its raw file, since the page itself is HTML. `None` for blank text.
    pub fn of(text: &str) -> Option<Self> {
        let text = text.trim().trim_matches('"').trim();
        let lower = text.to_ascii_lowercase();
        if text.is_empty() {
            None
        } else if lower.starts_with("http://") {
            Some(Self::Insecure)
        } else if lower.starts_with("https://") {
            Some(Self::Link(raw_github(text)))
        } else {
            Some(Self::File(text.to_string()))
        }
    }
}

/// The host, port and path (with any query) of an `https://` link, for the
/// request; the fragment stays in the browser and is dropped.
pub fn split_https(link: &str) -> Option<(&str, u16, &str)> {
    let rest = link.strip_prefix("https://")?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, 443),
    };
    (!host.is_empty()).then_some((host, port, path))
}

/// The file an imported theme is kept in, from its name, which comes from
/// outside: characters Windows forbids become `_`, it cannot climb out of
/// the themes folder, and a device name such as `CON` gets a `_` first.
pub fn file_stem(name: &str) -> String {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let safe: String = name
        .chars()
        .take(64)
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    let safe = safe.trim_matches(['.', ' ']);
    let upper = safe.to_ascii_uppercase();
    let device = DEVICES.contains(&upper.as_str())
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.ends_with(|ch: char| ch.is_ascii_digit()));
    match safe {
        "" => "theme".to_string(),
        _ if device => format!("_{safe}"),
        _ => safe.to_string(),
    }
}

fn raw_github(link: &str) -> String {
    let Some(path) = link.strip_prefix("https://github.com/") else {
        return link.to_string();
    };
    let parts: Vec<&str> = path.splitn(4, '/').collect();
    match parts[..] {
        [owner, repo, "blob", rest] => {
            format!("https://raw.githubusercontent.com/{owner}/{repo}/{rest}")
        }
        _ => link.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_read_with_or_without_the_hash_and_written_back() {
        assert_eq!(Rgb::from_hex("#7dbcFF"), Some(Rgb(0x7D, 0xBC, 0xFF)));
        assert_eq!(Rgb::from_hex(" 0a0B0c "), Some(Rgb(0x0A, 0x0B, 0x0C)));
        assert_eq!(Rgb(0x0A, 0xBC, 0xFF).hex(), "#0ABCFF");
    }

    #[test]
    fn a_theme_sets_the_colors_it_names_and_keeps_the_rest() {
        let file = ThemeFile::parse(
            r##"{"version": 1, "name": "Night", "text": "#010203", "background_alpha": 128}"##,
        )
        .unwrap();
        assert_eq!(file.name.as_deref(), Some("Night"));
        assert_eq!(file.version, 1);
        assert_eq!(file.theme.text, Rgb(1, 2, 3));
        assert_eq!(file.theme.background_alpha, 128);
        assert_eq!(file.theme.cpu, Theme::default().cpu);
        assert!(file.ignored.is_empty());
    }

    #[test]
    fn each_color_name_sets_its_own_field() {
        let mut theme = Theme::default();
        for (index, (_, color)) in COLORS.iter().enumerate() {
            *color(&mut theme) = Rgb(index as u8, 0, 0);
        }
        for (index, (_, color)) in COLORS.iter().enumerate() {
            assert_eq!(*color(&mut theme), Rgb(index as u8, 0, 0));
        }
        let names: std::collections::HashSet<_> = COLORS.iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), COLORS.len());
    }

    #[test]
    fn fields_it_cannot_use_are_ignored_and_named() {
        let file = ThemeFile::parse(
            r##"{"version": 2, "name": 7, "text": "red", "background_alpha": 300,
                "border": "#FFFFFF", "cpu": "#102030"}"##,
        )
        .unwrap();
        assert_eq!(file.version, 2);
        assert_eq!(file.name, None);
        assert_eq!(file.theme.text, Theme::default().text);
        assert_eq!(
            file.theme.background_alpha,
            Theme::default().background_alpha
        );
        assert_eq!(file.theme.cpu, Rgb(0x10, 0x20, 0x30));
        assert_eq!(file.ignored, ["background_alpha", "border", "name", "text"]);
    }

    #[test]
    fn text_that_is_not_a_versioned_json_object_is_not_a_theme() {
        for text in ["", "[1]", r##"{"text": "#010203"}"##, r#"{"version": 0}"#] {
            assert!(ThemeFile::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_typed_source_is_a_file_or_an_https_link() {
        assert_eq!(
            ThemeSource::of(" \"C:\\Temas\\noite.json\" "),
            Some(ThemeSource::File("C:\\Temas\\noite.json".into()))
        );
        assert_eq!(
            ThemeSource::of("https://example.com/t.json"),
            Some(ThemeSource::Link("https://example.com/t.json".into()))
        );
        assert_eq!(
            ThemeSource::of("HTTP://example.com/t.json"),
            Some(ThemeSource::Insecure)
        );
        assert_eq!(ThemeSource::of("  "), None);
    }

    #[test]
    fn an_https_link_splits_into_host_port_and_path() {
        assert_eq!(
            split_https("https://raw.githubusercontent.com/a/b/main/t.json?x=1#top"),
            Some(("raw.githubusercontent.com", 443, "/a/b/main/t.json?x=1"))
        );
        assert_eq!(
            split_https("https://example.com:8443"),
            Some(("example.com", 8443, "/"))
        );
        for link in [
            "http://example.com/",
            "https://",
            "https://:443/",
            "https://a:x/",
        ] {
            assert_eq!(split_https(link), None, "{link}");
        }
    }

    #[test]
    fn a_theme_name_becomes_a_safe_file_name() {
        assert_eq!(file_stem("Noite \u{1F319}"), "Noite \u{1F319}");
        assert_eq!(file_stem("..\\../a:b*c?"), "_.._a_b_c_");
        assert_eq!(file_stem(" . "), "theme");
        assert_eq!(file_stem("CON"), "_CON");
    }

    #[test]
    fn a_github_page_link_becomes_its_raw_file() {
        assert_eq!(
            ThemeSource::of("https://github.com/ana/temas/blob/main/dark/noite.json"),
            Some(ThemeSource::Link(
                "https://raw.githubusercontent.com/ana/temas/main/dark/noite.json".into()
            ))
        );
        // Only a file page moves: a repository page stays as it is.
        assert_eq!(
            ThemeSource::of("https://github.com/ana/temas"),
            Some(ThemeSource::Link("https://github.com/ana/temas".into()))
        );
    }

    #[test]
    fn hex_that_is_not_six_digits_is_refused() {
        for text in [
            "", "#", "#7DBCF", "#7DBCFFF", "#7DBCFG", "##7DBCF", "+7DBCF",
        ] {
            assert_eq!(Rgb::from_hex(text), None, "{text}");
        }
    }
}
