//! Turns the cell grid into an RGBA image, plus the pixel primitives widgets
//! reserve space for. The overlay window shows the image.
//!
//! Drawing happens on the CPU into an RGBA buffer: the overlay is a few
//! hundred pixels wide, and the CPU path is testable without a GPU.

mod font;

pub use font::Font;
use ratatui_core::buffer::{Buffer, Cell};
use ratatui_core::layout::Rect;
use ratatui_core::style::Color;

/// Room under each glyph for the thin colored line `infos.png` draws under
/// items, so the line never touches descenders.
pub const LINE_STRIP: u32 = 2;

/// Frame-time bars as in `infos.png`: 2 px wide with a 1 px gap.
const BAR_WIDTH: u32 = 2;
const BAR_GAP: u32 = 1;

/// The large FPS number is the regular font at this scale, as in `infos.png`.
pub const LARGE_SCALE: u32 = 2;

pub type Rgba = [u8; 4];

/// The grid font, the smaller font for secondary text such as hints, and the
/// font for the Chinese characters both lack.
pub struct Fonts {
    pub regular: Font,
    pub small: Font,
    pub cjk: Font,
}

impl Fonts {
    /// Terminus Bold 11x22 and 8x16, embedded unmodified with their SIL OFL
    /// 1.1 license. 11x22 is the size and weight measured on `infos.png`.
    /// Chinese is GNU Unifont 16x16 (SIL OFL 1.1), cut down by
    /// `examples/unifont_subset.rs` to the characters of the locale files.
    pub fn embedded() -> Self {
        Self {
            regular: Font::from_bdf(include_str!("../assets/terminus/ter-u22b.bdf")),
            small: Font::from_bdf(include_str!("../assets/terminus/ter-u16b.bdf")),
            cjk: Font::from_bdf(include_str!("../assets/unifont/unifont-subset.bdf")),
        }
    }

    /// A character drawn from the Chinese font, two cells wide, as ratatui
    /// lays out East Asian wide characters.
    pub fn is_wide(&self, ch: char) -> bool {
        !self.regular.contains(ch) && self.cjk.contains(ch)
    }

    /// Whether a typed character has a glyph. The Chinese font holds only the
    /// characters of the locale files, so most typed Chinese is refused
    /// rather than drawn blank.
    pub fn can_draw(&self, ch: char) -> bool {
        self.regular.contains(ch) || self.cjk.contains(ch)
    }

    /// Pixels of one grid cell, to turn a click into a cell.
    pub fn cell_width(&self) -> u32 {
        self.regular.width()
    }

    pub fn cell_height(&self) -> u32 {
        self.regular.height() + LINE_STRIP
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSize {
    /// The small font, sharing the baseline of the row's regular text.
    Small,
    /// The regular font at twice its size, from the top of the area.
    Large,
}

/// Drawing that the cell grid cannot express. Areas are in cells of the
/// buffer being drawn; the widget leaves those cells blank.
#[derive(Clone, Debug, PartialEq)]
pub enum Primitive {
    /// Vertical bars, newest at the right. Heights are fractions of the area.
    Graph {
        area: Rect,
        heights: Vec<f32>,
        color: Color,
    },
    /// A line in the strip under the last row of `area`: `track` across the
    /// whole width, then each segment's fraction of it from the left.
    Line {
        area: Rect,
        segments: Vec<(f32, Color)>,
        track: Color,
    },
    /// Text in a font size other than the grid's.
    Text {
        area: Rect,
        text: String,
        color: Color,
        size: TextSize,
    },
}

/// Straight (not premultiplied) RGBA pixels, row by row.
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Rgba>,
}

impl Canvas {
    pub fn pixel(&self, x: u32, y: u32) -> Rgba {
        self.pixels[(y * self.width + x) as usize]
    }
}

/// Draws `buffer`, then `primitives` on top. Only `Color::Rgb` is drawn as
/// given; any other color means `background` for a cell's background and
/// opaque white for text.
pub fn draw(buffer: &Buffer, primitives: &[Primitive], fonts: &Fonts, background: Rgba) -> Canvas {
    let area = buffer.area;
    let width = u32::from(area.width) * fonts.cell_width();
    let height = u32::from(area.height) * fonts.cell_height();
    let pixels = vec![background; (width * height) as usize];
    let mut canvas = Canvas {
        width,
        height,
        pixels,
    };
    let cells = buffer.content.iter().enumerate().map(|(index, cell)| {
        let column = index as u32 % u32::from(area.width);
        let row = index as u32 / u32::from(area.width);
        let (x, y) = (column * fonts.cell_width(), row * fonts.cell_height());
        (cell, x, y)
    });
    // Backgrounds first: a wide glyph spills into the next cell, whose
    // background would otherwise paint over its right half.
    let mut covered = false;
    for (cell, x, y) in cells.clone() {
        if !std::mem::take(&mut covered) {
            covered = draw_background(&mut canvas, fonts, cell, x, y);
        }
    }
    for (cell, x, y) in cells {
        let color = rgba(cell.fg).unwrap_or(WHITE);
        let baseline = y + fonts.regular.ascent();
        draw_char(
            &mut canvas,
            fonts,
            &fonts.regular,
            first_char(cell),
            (x, baseline),
            1,
            color,
        );
    }
    for primitive in primitives {
        draw_primitive(&mut canvas, fonts, primitive, area);
    }
    canvas
}

const WHITE: Rgba = [255, 255, 255, 255];

fn rgba(color: Color) -> Option<Rgba> {
    match color {
        Color::Rgb(r, g, b) => Some([r, g, b, 255]),
        _ => None,
    }
}

fn first_char(cell: &Cell) -> char {
    cell.symbol().chars().next().unwrap_or(' ')
}

/// Paints the cell's background, across both cells of a wide character:
/// ratatui resets the cell after one, dropping a row's selection color there.
/// Returns whether the next cell is covered.
fn draw_background(canvas: &mut Canvas, fonts: &Fonts, cell: &Cell, x: u32, y: u32) -> bool {
    let wide = fonts.is_wide(first_char(cell));
    if let Some(background) = rgba(cell.bg) {
        let cells = if wide { 2 } else { 1 };
        canvas.fill(
            x,
            y,
            cells * fonts.cell_width(),
            fonts.cell_height(),
            background,
        );
    }
    wide
}

/// Draws `ch` from `base`, or from the Chinese font when it is wide: centered
/// in two columns of `base`. Glyphs of either font share `baseline`. Returns
/// the columns taken.
fn draw_char(
    canvas: &mut Canvas,
    fonts: &Fonts,
    base: &Font,
    ch: char,
    (x, baseline): (u32, u32),
    scale: u32,
    color: Rgba,
) -> u32 {
    let (font, columns) = if fonts.is_wide(ch) {
        (&fonts.cjk, 2)
    } else {
        (base, 1)
    };
    let left = x + (columns * base.width()).saturating_sub(font.width()) / 2 * scale;
    let top = baseline.saturating_sub(font.ascent() * scale);
    canvas.glyph(font, ch, (left, top), scale, color);
    columns
}

/// Pixel rectangle `(x, y, width, height)` of cells relative to the buffer.
fn pixels_of(area: Rect, origin: Rect, fonts: &Fonts) -> (u32, u32, u32, u32) {
    let x = u32::from(area.x.saturating_sub(origin.x)) * fonts.cell_width();
    let y = u32::from(area.y.saturating_sub(origin.y)) * fonts.cell_height();
    let width = u32::from(area.width) * fonts.cell_width();
    let height = u32::from(area.height) * fonts.cell_height();
    (x, y, width, height)
}

fn draw_primitive(canvas: &mut Canvas, fonts: &Fonts, primitive: &Primitive, origin: Rect) {
    match primitive {
        Primitive::Graph {
            area,
            heights,
            color,
        } => {
            let color = rgba(*color).unwrap_or(WHITE);
            draw_graph(canvas, pixels_of(*area, origin, fonts), heights, color);
        }
        Primitive::Line {
            area,
            segments,
            track,
        } => {
            draw_line(canvas, pixels_of(*area, origin, fonts), segments, *track);
        }
        Primitive::Text {
            area,
            text,
            color,
            size,
        } => {
            let (x, y, _, _) = pixels_of(*area, origin, fonts);
            let color = rgba(*color).unwrap_or(WHITE);
            draw_text(canvas, fonts, (x, y), text, color, *size);
        }
    }
}

fn draw_text(
    canvas: &mut Canvas,
    fonts: &Fonts,
    (x, y): (u32, u32),
    text: &str,
    color: Rgba,
    size: TextSize,
) {
    let (font, scale) = match size {
        TextSize::Large => (&fonts.regular, LARGE_SCALE),
        TextSize::Small => (&fonts.small, 1),
    };
    let baseline = y + fonts.regular.ascent() * scale;
    let mut left = x;
    for ch in text.chars() {
        let columns = draw_char(canvas, fonts, font, ch, (left, baseline), scale, color);
        left += columns * font.width() * scale;
    }
}

fn draw_graph(
    canvas: &mut Canvas,
    (x, y, width, height): (u32, u32, u32, u32),
    heights: &[f32],
    color: Rgba,
) {
    let step = BAR_WIDTH + BAR_GAP;
    for (index, fraction) in heights.iter().rev().enumerate() {
        let Some(right) = width.checked_sub(index as u32 * step) else {
            break;
        };
        if right < BAR_WIDTH {
            break;
        }
        let bar = (fraction.clamp(0.0, 1.0) * height as f32).round() as u32;
        canvas.fill(
            x + right - BAR_WIDTH,
            y + height - bar,
            BAR_WIDTH,
            bar,
            color,
        );
    }
}

fn draw_line(
    canvas: &mut Canvas,
    (x, y, width, height): (u32, u32, u32, u32),
    segments: &[(f32, Color)],
    track: Color,
) {
    let top = y + height - LINE_STRIP;
    canvas.fill(x, top, width, LINE_STRIP, rgba(track).unwrap_or(WHITE));
    let mut left = x;
    for (fraction, color) in segments {
        let length = (fraction.clamp(0.0, 1.0) * width as f32).round() as u32;
        canvas.fill(left, top, length, LINE_STRIP, rgba(*color).unwrap_or(WHITE));
        left += length;
    }
}

impl Canvas {
    /// Fills a rectangle, clipped to the canvas.
    fn fill(&mut self, x: u32, y: u32, width: u32, height: u32, color: Rgba) {
        let right = (x + width).min(self.width);
        let bottom = (y + height).min(self.height);
        for row in y.min(bottom)..bottom {
            let start = (row * self.width) as usize;
            self.pixels[start + x.min(right) as usize..start + right as usize].fill(color);
        }
    }

    /// Draws the set pixels of a glyph, each as a `scale`-sized square.
    fn glyph(&mut self, font: &Font, ch: char, (x, y): (u32, u32), scale: u32, color: Rgba) {
        for (row, bits) in font.glyph(ch).iter().enumerate() {
            let top = y + row as u32 * scale;
            for column in (0..font.width()).filter(|c| font::is_set(*bits, *c)) {
                self.fill(x + column * scale, top, scale, scale, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: Rgba = [1, 2, 3, 200];
    const RED: Color = Color::Rgb(255, 0, 0);
    const RED_PIXEL: Rgba = [255, 0, 0, 255];
    const GRAY: Color = Color::Rgb(9, 9, 9);

    fn canvas(width: u16, height: u16, primitives: &[Primitive]) -> Canvas {
        let buffer = Buffer::empty(Rect::new(0, 0, width, height));
        draw(&buffer, primitives, &Fonts::embedded(), BG)
    }

    #[test]
    fn embedded_fonts_have_the_characters_the_screens_need() {
        // Every character of the user-facing text, plus what the code adds.
        // Chinese comes from the Unifont subset; a failure here after a text
        // change means running `examples/unifont_subset.rs` again.
        let locales = concat!(
            include_str!("../../core/locales/en.json"),
            include_str!("../../core/locales/pt-BR.json"),
            include_str!("../../core/locales/zh-CN.json"),
            include_str!("../../core/locales/zh-TW.json"),
        );
        let needed: String = locales.chars().filter(|ch| !ch.is_whitespace()).collect();
        let fonts = Fonts::embedded();
        for font in [&fonts.regular, &fonts.small] {
            for ch in needed.chars().chain("0123456789°—[]_".chars()) {
                let font = if fonts.is_wide(ch) { &fonts.cjk } else { font };
                assert!(font.contains(ch), "{ch}");
                assert!(font.glyph(ch).iter().any(|row| *row != 0), "{ch}");
            }
            assert!(font.glyph(' ').iter().all(|row| *row == 0));
        }
    }

    #[test]
    fn only_characters_some_font_has_can_be_drawn() {
        let fonts = Fonts::embedded();
        for ch in ['a', 'ç', 'Ω', '设'] {
            assert!(fonts.can_draw(ch), "{ch}");
        }
        // Not in the Unifont subset, and no emoji anywhere.
        for ch in ['龍', '🎮'] {
            assert!(!fonts.can_draw(ch), "{ch}");
        }
    }

    fn chinese_cell(background: Option<Color>) -> (Fonts, Canvas) {
        let fonts = Fonts::embedded();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
        if let Some(background) = background {
            buffer.set_style(
                buffer.area,
                ratatui_core::style::Style::new().bg(background),
            );
        }
        buffer.set_string(0, 0, "设", ratatui_core::style::Style::new().fg(RED));
        let canvas = draw(&buffer, &[], &fonts, BG);
        (fonts, canvas)
    }

    #[test]
    fn chinese_takes_two_cells_centered_on_the_baseline() {
        let (fonts, canvas) = chinese_cell(None);
        let x = (2 * fonts.cell_width() - fonts.cjk.width()) / 2;
        let y = fonts.regular.ascent() - fonts.cjk.ascent();
        assert_glyph_at(&canvas, &fonts.cjk, '设', (x, y), 1);
    }

    #[test]
    fn a_background_covers_both_cells_of_chinese() {
        let (fonts, canvas) = chinese_cell(Some(GRAY));
        let bottom = fonts.cell_height() - 1;
        for x in [0, 2 * fonts.cell_width() - 1, 2 * fonts.cell_width()] {
            assert_eq!(canvas.pixel(x, bottom), [9, 9, 9, 255], "{x}");
        }
    }

    #[test]
    fn small_chinese_shares_the_baseline_of_the_row() {
        let fonts = Fonts::embedded();
        let small = Primitive::Text {
            area: Rect::new(0, 0, 3, 1),
            text: "8设".into(),
            color: RED,
            size: TextSize::Small,
        };
        let canvas = canvas(3, 1, &[small]);
        let x = fonts.small.width() + (2 * fonts.small.width() - fonts.cjk.width()) / 2;
        let y = fonts.regular.ascent() - fonts.cjk.ascent();
        assert_glyph_at(&canvas, &fonts.cjk, '设', (x, y), 1);
    }

    #[test]
    fn canvas_is_the_grid_in_pixels() {
        let fonts = Fonts::embedded();
        let canvas = canvas(3, 2, &[]);
        assert_eq!(canvas.width, 3 * fonts.cell_width());
        assert_eq!(canvas.height, 2 * (fonts.regular.height() + LINE_STRIP));
        assert!(canvas.pixels.iter().all(|p| *p == BG));
    }

    #[test]
    fn draws_text_inside_its_cell_and_above_the_line_strip() {
        let fonts = Fonts::embedded();
        let (width, height) = (fonts.cell_width(), fonts.cell_height());
        let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));
        buffer[(0, 0)].set_char('g').set_fg(RED);
        let canvas = draw(&buffer, &[], &fonts, BG);
        let in_cell = |x: u32| (0..height).any(|y| canvas.pixel(x, y) == RED_PIXEL);
        assert!((0..width).any(in_cell));
        assert!(!(width..2 * width).any(in_cell));
        for x in 0..width {
            for y in fonts.regular.height()..height {
                assert_eq!(canvas.pixel(x, y), BG);
            }
        }
    }

    #[test]
    fn graph_puts_the_newest_bar_at_the_right() {
        let fonts = Fonts::embedded();
        let (right, bottom) = (fonts.cell_width(), fonts.cell_height());
        let graph = Primitive::Graph {
            area: Rect::new(0, 0, 1, 1),
            heights: vec![1.0, 0.5],
            color: RED,
        };
        let canvas = canvas(1, 1, &[graph]);
        // Newest: the last 2 px, half the height.
        assert_eq!(canvas.pixel(right - 1, bottom / 2), RED_PIXEL);
        assert_eq!(canvas.pixel(right - 1, bottom / 2 - 1), BG);
        // A 1 px gap, then the older full-height bar.
        assert_eq!(canvas.pixel(right - 3, bottom - 1), BG);
        assert_eq!(canvas.pixel(right - 4, 0), RED_PIXEL);
        assert_eq!(canvas.pixel(right - 6, bottom - 1), BG);
    }

    #[test]
    fn line_fills_its_fraction_over_the_track() {
        let fonts = Fonts::embedded();
        let line = Primitive::Line {
            area: Rect::new(0, 0, 2, 1),
            segments: vec![(0.5, RED)],
            track: GRAY,
        };
        let canvas = canvas(2, 1, &[line]);
        let half = fonts.cell_width();
        for y in fonts.regular.height()..fonts.cell_height() {
            assert_eq!(canvas.pixel(half - 1, y), RED_PIXEL);
            assert_eq!(canvas.pixel(half, y), [9, 9, 9, 255]);
        }
        assert_eq!(canvas.pixel(0, fonts.regular.height() - 1), BG);
    }

    fn assert_glyph_at(canvas: &Canvas, font: &Font, ch: char, (x, y): (u32, u32), scale: u32) {
        for (row, bits) in font.glyph(ch).iter().enumerate() {
            for column in 0..font.width() {
                let expected = if font::is_set(*bits, column) {
                    RED_PIXEL
                } else {
                    BG
                };
                let at = (
                    x + column * scale + scale - 1,
                    y + row as u32 * scale + scale - 1,
                );
                assert_eq!(canvas.pixel(at.0, at.1), expected, "{column},{row}");
            }
        }
    }

    #[test]
    fn large_text_doubles_the_regular_font() {
        let fonts = Fonts::embedded();
        let text = |size| Primitive::Text {
            area: Rect::new(0, 0, 2, 2),
            text: "8".into(),
            color: RED,
            size,
        };
        let canvas = canvas(2, 2, &[text(TextSize::Large)]);
        assert_glyph_at(&canvas, &fonts.regular, '8', (0, 0), 2);
    }

    #[test]
    fn small_text_shares_the_baseline_of_the_row() {
        let fonts = Fonts::embedded();
        let small = Primitive::Text {
            area: Rect::new(0, 0, 2, 1),
            text: "8".into(),
            color: RED,
            size: TextSize::Small,
        };
        let canvas = canvas(2, 1, &[small]);
        let shift = fonts.regular.ascent() - fonts.small.ascent();
        assert_glyph_at(&canvas, &fonts.small, '8', (0, shift), 1);
    }

    #[test]
    fn primitives_outside_the_canvas_are_clipped() {
        let far = Rect::new(50, 50, 3, 3);
        let text = |size| Primitive::Text {
            area: far,
            text: "88".into(),
            color: RED,
            size,
        };
        let canvas = canvas(
            1,
            1,
            &[
                Primitive::Graph {
                    area: far,
                    heights: vec![1.0; 9],
                    color: RED,
                },
                Primitive::Line {
                    area: far,
                    segments: vec![(1.0, RED)],
                    track: GRAY,
                },
                text(TextSize::Large),
                text(TextSize::Small),
            ],
        );
        assert!(canvas.pixels.iter().all(|p| *p == BG));
    }
}
