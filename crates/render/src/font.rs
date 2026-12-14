//! Bitmap fonts read from BDF files embedded in the program.

use std::collections::HashMap;

pub struct Font {
    width: u32,
    height: u32,
    ascent: u32,
    fallback: char,
    /// How much of each pixel the glyph covers, 0 to 255, row by row:
    /// `width` x `height` values. A bitmap font has only 0 and 255.
    glyphs: HashMap<char, Vec<u8>>,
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
        font.glyphs = read_glyphs(bdf, font.width);
        font
    }

    /// A TrueType or OpenType font, rasterized anti-aliased with `fontdue`
    /// into cells `height` pixels tall: the size is chosen so its ascent and
    /// descent fill the cell, which is as wide as its `M` (only monospaced
    /// fonts are offered, so every advance is that one). Only characters
    /// below U+3000 are kept, as Chinese comes from Unifont. `None` when the
    /// bytes are not a font `fontdue` reads.
    pub fn from_ttf(bytes: &[u8], height: u32) -> Option<Self> {
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()?;
        let unit = font.horizontal_line_metrics(1.0)?;
        let px = height as f32 / (unit.ascent - unit.descent);
        let cell = Cell {
            width: font.metrics('M', px).advance_width.round().max(1.0) as u32,
            height,
            ascent: ((unit.ascent * px).round() as u32).min(height),
        };
        let glyphs = font
            .chars()
            .keys()
            .filter(|ch| **ch >= ' ' && **ch < '\u{3000}')
            .map(|&ch| (ch, cell.place(&font.rasterize(ch, px))))
            .collect();
        Some(Self {
            width: cell.width,
            height,
            ascent: cell.ascent,
            fallback: '?',
            glyphs,
        })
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

    /// The glyph's coverage, row by row; a character the font lacks gets its
    /// `DEFAULT_CHAR`.
    pub fn glyph(&self, ch: char) -> &[u8] {
        self.glyphs
            .get(&ch)
            .or_else(|| self.glyphs.get(&self.fallback))
            .map_or(&[], Vec::as_slice)
    }
}

/// The cell a rasterized glyph is placed in.
struct Cell {
    width: u32,
    height: u32,
    /// Pixels from the top to the baseline.
    ascent: u32,
}

impl Cell {
    /// The glyph's coverage at its place in the cell, clipped to it.
    /// `fontdue` gives `ymin` as the bitmap's bottom edge above the
    /// baseline, and the rows from the top.
    fn place(&self, (metrics, bitmap): &(fontdue::Metrics, Vec<u8>)) -> Vec<u8> {
        let mut cell = vec![0u8; (self.width * self.height) as usize];
        let top = self.ascent as i32 - (metrics.ymin + metrics.height as i32);
        let columns = metrics.width.max(1);
        for (at, &coverage) in bitmap.iter().enumerate() {
            let x = metrics.xmin + (at % columns) as i32;
            let y = top + (at / columns) as i32;
            let inside =
                (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y);
            if inside {
                cell[(y as u32 * self.width + x as u32) as usize] = coverage;
            }
        }
        cell
    }
}

fn read_glyphs(bdf: &str, width: u32) -> HashMap<char, Vec<u8>> {
    let mut glyphs = HashMap::new();
    let mut code = None;
    let mut rows: Option<Vec<u8>> = None;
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
            let bits = read_row(line);
            rows.extend((0..width).map(|column| if is_set(bits, column) { 255 } else { 0 }));
        }
    }
    glyphs
}

/// A BDF row is hex padded to whole bytes, leftmost pixel first.
fn read_row(hex: &str) -> u32 {
    let bits = (hex.len() * 4).min(32) as u32;
    u32::from_str_radix(hex, 16).unwrap_or(0) << (32 - bits)
}

/// Whether the pixel at `column` of a BDF row is set.
fn is_set(row: u32, column: u32) -> bool {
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
        assert_eq!(font.glyph('A'), [255, 0, 255, 0, 255, 0]);
    }

    #[test]
    fn an_installed_font_fills_cells_of_the_height_asked_anti_aliased() {
        // Consolas ships with every Windows.
        let bytes = std::fs::read(r"C:\Windows\Fonts\consola.ttf").expect("Consolas");
        let font = Font::from_ttf(&bytes, 22).unwrap();
        assert_eq!(font.height(), 22);
        assert!((10..=13).contains(&font.width()), "{}", font.width());
        assert!((15..=19).contains(&font.ascent()), "{}", font.ascent());
        let m = font.glyph('M');
        assert_eq!(m.len() as u32, font.width() * font.height());
        // Edges are partly covered, not only on or off.
        assert!(m.iter().any(|c| (1..255).contains(c)));
        assert!(font.glyph(' ').iter().all(|c| *c == 0));
        assert!(font.contains('ç') && font.contains('°'));
        assert!(Font::from_ttf(b"not a font", 22).is_none());
    }

    #[test]
    fn unknown_character_uses_the_default_char() {
        let font = Font::from_bdf(TINY);
        assert_eq!(font.glyph('z'), font.glyph('A'));
    }
}
