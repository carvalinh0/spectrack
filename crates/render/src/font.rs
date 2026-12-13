//! Bitmap fonts read from BDF files embedded in the program.

use std::collections::HashMap;

pub struct Font {
    width: u32,
    height: u32,
    ascent: u32,
    fallback: char,
    /// One entry per pixel row; bit 31 is the leftmost pixel.
    glyphs: HashMap<char, Vec<u32>>,
}

impl Font {
    /// Reads a BDF font whose glyphs all fill the cell (`BBX` equal to
    /// `FONTBOUNDINGBOX`), as every glyph of Terminus and Spleen does.
    pub fn from_bdf(bdf: &str) -> Self {
        let mut font = Self {
            width: 0,
            height: 0,
            ascent: 0,
            fallback: ' ',
            glyphs: HashMap::new(),
        };
        for line in bdf.lines().map(str::trim) {
            font.read_property(line);
        }
        font.glyphs = read_glyphs(bdf);
        font
    }

    fn read_property(&mut self, line: &str) {
        let mut words = line.split_whitespace();
        let number = |word: Option<&str>| word.and_then(|w| w.parse::<i64>().ok()).unwrap_or(0);
        match words.next() {
            Some("FONTBOUNDINGBOX") => {
                self.width = number(words.next()) as u32;
                self.height = number(words.next()) as u32;
                let _x_offset = words.next();
                // The box starts at the descent, below the baseline.
                self.ascent = (self.height as i64 + number(words.next())) as u32;
            }
            Some("DEFAULT_CHAR") => {
                self.fallback = char::from_u32(number(words.next()) as u32).unwrap_or(' ');
            }
            _ => {}
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Pixels from the top of the cell to the baseline.
    pub fn ascent(&self) -> u32 {
        self.ascent
    }

    pub fn contains(&self, ch: char) -> bool {
        self.glyphs.contains_key(&ch)
    }

    /// The glyph's rows; a character the font lacks gets its `DEFAULT_CHAR`.
    pub fn glyph(&self, ch: char) -> &[u32] {
        self.glyphs
            .get(&ch)
            .or_else(|| self.glyphs.get(&self.fallback))
            .map_or(&[], Vec::as_slice)
    }
}

fn read_glyphs(bdf: &str) -> HashMap<char, Vec<u32>> {
    let mut glyphs = HashMap::new();
    let mut code = None;
    let mut rows: Option<Vec<u32>> = None;
    for line in bdf.lines().map(str::trim) {
        if let Some(number) = line.strip_prefix("ENCODING ") {
            code = number.parse().ok().and_then(char::from_u32);
        } else if line == "BITMAP" {
            rows = Some(Vec::new());
        } else if line == "ENDCHAR" {
            if let (Some(ch), Some(rows)) = (code.take(), rows.take()) {
                glyphs.insert(ch, rows);
            }
        } else if let Some(rows) = rows.as_mut() {
            rows.push(read_row(line));
        }
    }
    glyphs
}

/// A BDF row is hex padded to whole bytes, leftmost pixel first.
fn read_row(hex: &str) -> u32 {
    let bits = (hex.len() * 4).min(32) as u32;
    u32::from_str_radix(hex, 16).unwrap_or(0) << (32 - bits)
}

/// Whether the pixel at `column` of a glyph row is set.
pub fn is_set(row: u32, column: u32) -> bool {
    row & (0x8000_0000 >> column) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: &str = "STARTFONT 2.1
FONTBOUNDINGBOX 3 2 0 -1
DEFAULT_CHAR 65
STARTCHAR A
ENCODING 65
BBX 3 2 0 -1
BITMAP
A0
40
ENDCHAR
ENDFONT";

    #[test]
    fn reads_size_baseline_and_rows() {
        let font = Font::from_bdf(TINY);
        assert_eq!((font.width(), font.height(), font.ascent()), (3, 2, 1));
        let rows = font.glyph('A');
        assert!(is_set(rows[0], 0) && !is_set(rows[0], 1) && is_set(rows[0], 2));
        assert!(!is_set(rows[1], 0) && is_set(rows[1], 1));
    }

    #[test]
    fn unknown_character_uses_the_default_char() {
        let font = Font::from_bdf(TINY);
        assert_eq!(font.glyph('z'), font.glyph('A'));
    }
}
