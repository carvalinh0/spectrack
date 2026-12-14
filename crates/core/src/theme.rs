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
    fn hex_that_is_not_six_digits_is_refused() {
        for text in [
            "", "#", "#7DBCF", "#7DBCFFF", "#7DBCFG", "##7DBCF", "+7DBCF",
        ] {
            assert_eq!(Rgb::from_hex(text), None, "{text}");
        }
    }
}
