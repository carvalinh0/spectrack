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
/// items, so the line never touches descenders; at the reference size.
const LINE_STRIP: u32 = 2;

/// Frame-time bars as in `infos.png`: 2 px wide with a 1 px gap, at the
/// reference size. A line graph is as thick as a bar is wide, so both
/// styles read alike.
const BAR_WIDTH: u32 = 2;
const BAR_GAP: u32 = 1;

/// The height of the Terminus Bold size measured on `infos.png`; the pixel
/// sizes above grow in proportion to a larger font.
const REFERENCE_HEIGHT: u32 = 22;

/// The grid sizes embedded for the overlay's scale (user ruling,
/// 2026-12-14: whole font sizes stay sharp where stretching would not):
/// about 100%, 125% and 150%. 200% is the 22 px size drawn twice as big.
#[cfg(test)]
const TERMINUS_HEIGHTS: [u32; 3] = [22, 28, 32];

/// The font height and the whole-pixel zoom that draw the overlay at
/// `percent` of its size; a percent without its own size draws at 100%.
pub fn overlay_size(percent: u16) -> (u32, u32) {
    match percent {
        125 => (28, 1),
        150 => (32, 1),
        200 => (REFERENCE_HEIGHT, 2),
        _ => (REFERENCE_HEIGHT, 1),
    }
}
/// A usage fill at 40%: what is behind the overlay shows through, and the
/// row's text stays readable over it.
const FILL_ALPHA: u8 = 102;
const OPAQUE: u8 = 255;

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
        Self::terminus(REFERENCE_HEIGHT, true)
    }

    /// The grid font `height` pixels tall, one of `TERMINUS_HEIGHTS`, with
    /// a small font in the same proportion as 16 is to 22; any other height
    /// gets the reference size. Bold, or Terminus normal: same cells, thinner
    /// strokes. Only the sizes asked for are read.
    pub fn terminus(height: u32, bold: bool) -> Self {
        let (regular, small) = match (height, bold) {
            (28, true) => (
                include_str!("../assets/terminus/ter-u28b.bdf"),
                include_str!("../assets/terminus/ter-u20b.bdf"),
            ),
            (28, false) => (
                include_str!("../assets/terminus/ter-u28n.bdf"),
                include_str!("../assets/terminus/ter-u20n.bdf"),
            ),
            (32, true) => (
                include_str!("../assets/terminus/ter-u32b.bdf"),
                include_str!("../assets/terminus/ter-u24b.bdf"),
            ),
            (32, false) => (
                include_str!("../assets/terminus/ter-u32n.bdf"),
                include_str!("../assets/terminus/ter-u24n.bdf"),
            ),
            (_, true) => (
                include_str!("../assets/terminus/ter-u22b.bdf"),
                include_str!("../assets/terminus/ter-u16b.bdf"),
            ),
            (_, false) => (
                include_str!("../assets/terminus/ter-u22n.bdf"),
                include_str!("../assets/terminus/ter-u16n.bdf"),
            ),
        };
        Self {
            regular: Font::from_bdf(regular),
            small: Font::from_bdf(small),
            cjk: Font::from_bdf(include_str!("../assets/unifont/unifont-subset.bdf")),
        }
    }

    /// A font installed on Windows, from its file, at `height` pixels, with
    /// a small font paired as Terminus pairs its sizes, so hints keep the
    /// same proportion whatever font the user picks. `None` when the file
    /// is not a font `fontdue` reads.
    pub fn installed(bytes: &[u8], height: u32) -> Option<Self> {
        let small = match height {
            28 => 20,
            32 => 24,
            _ => 16,
        };
        Some(Self {
            regular: Font::from_ttf(bytes, height)?,
            small: Font::from_ttf(bytes, small)?,
            cjk: Font::from_bdf(include_str!("../assets/unifont/unifont-subset.bdf")),
        })
    }

    /// `pixels` at the reference size, grown with the grid font and rounded.
    fn grown(&self, pixels: u32) -> u32 {
        (pixels * self.regular.height() + REFERENCE_HEIGHT / 2) / REFERENCE_HEIGHT
    }

    /// The strip under each row for its colored line.
    pub fn line_strip(&self) -> u32 {
        self.grown(LINE_STRIP)
    }

    /// The width of a graph's bar, and the thickness of a line graph.
    pub fn bar_width(&self) -> u32 {
        self.grown(BAR_WIDTH)
    }

    pub fn bar_gap(&self) -> u32 {
        self.grown(BAR_GAP)
    }

    /// Unifont is 16 px tall: drawn twice as big once a row fits that.
    fn cjk_scale(&self) -> u32 {
        (self.regular.height() / self.cjk.height()).max(1)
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
        self.regular.height() + self.line_strip()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSize {
    /// The small font, sharing the baseline of the row's regular text.
    Small,
    /// The regular font at twice its size, from the top of the area.
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphStyle {
    /// Vertical bars, as the frame-time graph of `infos.png`.
    Bars,
    /// A line joining the values.
    Line,
    /// One vertical bar per value, spread across the width, such as the
    /// usage of each CPU thread.
    Columns,
}

/// Drawing that the cell grid cannot express. Areas are in cells of the
/// buffer being drawn; the widget leaves those cells blank.
#[derive(Clone, Debug, PartialEq)]
pub enum Primitive {
    /// Recent values, newest at the right. Heights are fractions of the
    /// area.
    Graph {
        area: Rect,
        heights: Vec<f32>,
        color: Color,
        style: GraphStyle,
    },
    /// A line in the strip under the last row of `area`: `track` across the
    /// whole width, then each segment's fraction of it from the left.
    Line {
        area: Rect,
        segments: Vec<(f32, Color)>,
        track: Color,
    },
    /// Each segment's fraction of `area`'s width from the left, behind the
    /// grid's text and above the line strip, so filled rows stay apart.
    Fill {
        area: Rect,
        segments: Vec<(f32, Color)>,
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
    /// Opacity of what is being drawn over the background: text's or
    /// graphs', per `Opacity`.
    alpha: u8,
}

/// Opacity of text and of graphs, apart from the background's. The large
/// FPS number counts as text; lines, bars, fills and graphs as graphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opacity {
    pub text: u8,
    pub graphs: u8,
}

impl Opacity {
    pub const FULL: Self = Self {
        text: u8::MAX,
        graphs: u8::MAX,
    };

    fn of(self, primitive: &Primitive) -> u8 {
        match primitive {
            Primitive::Text { .. } => self.text,
            _ => self.graphs,
        }
    }
}

impl Canvas {
    #[cfg(test)]
    fn pixel(&self, x: u32, y: u32) -> Rgba {
        self.pixels[(y * self.width + x) as usize]
    }
}

/// `color` at `alpha` over `under`, both straight alpha.
fn over(color: Rgba, alpha: f32, under: Rgba) -> Rgba {
    if alpha >= 1.0 {
        return color;
    }
    let below = f32::from(under[3]) / 255.0 * (1.0 - alpha);
    let total = alpha + below;
    if total <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mix = |i: usize| {
        ((f32::from(color[i]) * alpha + f32::from(under[i]) * below) / total).round() as u8
    };
    [mix(0), mix(1), mix(2), (total * 255.0).round() as u8]
}

/// Draws `buffer`, then `primitives` on top. Only `Color::Rgb` is drawn as
/// given; any other color means `background` for a cell's background and
/// opaque white for text. Everything but the background is drawn at its
/// `opacity`, so text and graphs can be see-through apart from it.
pub fn draw(
    buffer: &Buffer,
    primitives: &[Primitive],
    fonts: &Fonts,
    background: Rgba,
    opacity: Opacity,
) -> Canvas {
    let area = buffer.area;
    let width = u32::from(area.width) * fonts.cell_width();
    let height = u32::from(area.height) * fonts.cell_height();
    let pixels = vec![background; (width * height) as usize];
    let mut canvas = Canvas {
        width,
        height,
        pixels,
        alpha: u8::MAX,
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
    let (behind, front): (Vec<_>, Vec<_>) = primitives
        .iter()
        .partition(|p| matches!(p, Primitive::Fill { .. }));
    for primitive in behind {
        canvas.alpha = opacity.of(primitive);
        draw_primitive(&mut canvas, fonts, primitive, area);
    }
    canvas.alpha = opacity.text;
    // Most of a grid is blank, and a space has no pixels to draw.
    for (cell, x, y) in cells.filter(|(cell, _, _)| first_char(cell) != ' ') {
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
    for primitive in front {
        canvas.alpha = opacity.of(primitive);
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
    let (font, columns, glyph_scale) = if fonts.is_wide(ch) {
        (&fonts.cjk, 2, scale * fonts.cjk_scale())
    } else {
        (base, 1, scale)
    };
    let room = columns * base.width() * scale;
    let left = x + room.saturating_sub(font.width() * glyph_scale) / 2;
    let top = baseline.saturating_sub(font.ascent() * glyph_scale);
    canvas.glyph(font, ch, (left, top), glyph_scale, color);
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
            style,
        } => {
            let color = rgba(*color).unwrap_or(WHITE);
            let pixels = pixels_of(*area, origin, fonts);
            match style {
                GraphStyle::Bars => draw_graph(canvas, fonts, pixels, heights, color),
                GraphStyle::Line => draw_line_graph(canvas, fonts, pixels, heights, color),
                GraphStyle::Columns => draw_columns(canvas, fonts, pixels, heights, color),
            }
        }
        Primitive::Line {
            area,
            segments,
            track,
        } => {
            draw_line(
                canvas,
                fonts,
                pixels_of(*area, origin, fonts),
                segments,
                *track,
            );
        }
        Primitive::Fill { area, segments } => {
            draw_fill(canvas, fonts, pixels_of(*area, origin, fonts), segments);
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
    fonts: &Fonts,
    (x, y, width, height): (u32, u32, u32, u32),
    heights: &[f32],
    color: Rgba,
) {
    let (bar, step) = (fonts.bar_width(), fonts.bar_width() + fonts.bar_gap());
    for (index, fraction) in heights.iter().rev().enumerate() {
        let Some(right) = width.checked_sub(index as u32 * step) else {
            break;
        };
        if right < bar {
            break;
        }
        let length = (fraction.clamp(0.0, 1.0) * height as f32).round() as u32;
        canvas.fill(x + right - bar, y + height - length, bar, length, color);
    }
}

fn draw_line(
    canvas: &mut Canvas,
    fonts: &Fonts,
    (x, y, width, height): (u32, u32, u32, u32),
    segments: &[(f32, Color)],
    track: Color,
) {
    let strip = fonts.line_strip();
    let top = y + height - strip;
    let end = draw_segments(canvas, (x, top, width, strip), segments, OPAQUE);
    // The track only after the segments, so a see-through segment shows what
    // is behind the overlay rather than the track.
    let track = rgba(track).unwrap_or(WHITE);
    canvas.fill(end, top, (x + width).saturating_sub(end), strip, track);
}

fn draw_fill(
    canvas: &mut Canvas,
    fonts: &Fonts,
    (x, y, width, height): (u32, u32, u32, u32),
    segments: &[(f32, Color)],
) {
    let rows = height.saturating_sub(fonts.line_strip());
    draw_segments(canvas, (x, y, width, rows), segments, FILL_ALPHA);
}

/// Each segment's fraction of `width`, side by side from the left, at
/// `alpha`. Returns where the last one ends.
fn draw_segments(
    canvas: &mut Canvas,
    (x, y, width, height): (u32, u32, u32, u32),
    segments: &[(f32, Color)],
    alpha: u8,
) -> u32 {
    let mut left = x;
    for (fraction, color) in segments {
        let length = (fraction.clamp(0.0, 1.0) * width as f32).round() as u32;
        let [r, g, b, _] = rgba(*color).unwrap_or(WHITE);
        canvas.fill(left, y, length, height, [r, g, b, alpha]);
        left += length;
    }
    left
}

/// One column per value growing up from the bottom, the width split evenly
/// between them. A bar's gap after each keeps neighbours apart.
fn draw_columns(
    canvas: &mut Canvas,
    fonts: &Fonts,
    (x, y, width, height): (u32, u32, u32, u32),
    fractions: &[f32],
    color: Rgba,
) {
    let count = fractions.len().max(1) as u32;
    let pitch = width / count;
    let thickness = pitch.saturating_sub(fonts.bar_gap()).max(1);
    for (index, fraction) in fractions.iter().enumerate() {
        let start = index as u32 * pitch;
        let length = (fraction.clamp(0.0, 1.0) * height as f32).round() as u32;
        canvas.fill(x + start, y + height - length, thickness, length, color);
    }
}

/// The values joined at the places of the bars of `draw_graph`, so both
/// styles keep the same time scale. The line is as thick as a bar and
/// stays inside the area at either end of the range.
fn draw_line_graph(
    canvas: &mut Canvas,
    fonts: &Fonts,
    (x, y, width, height): (u32, u32, u32, u32),
    heights: &[f32],
    color: Rgba,
) {
    let (line, step) = (fonts.bar_width(), fonts.bar_width() + fonts.bar_gap());
    let room = height.saturating_sub(line) as f32;
    let points: Vec<(u32, f32)> = heights
        .iter()
        .rev()
        .enumerate()
        .map_while(|(index, fraction)| {
            let right = width.checked_sub(index as u32 * step)?;
            let top = y as f32 + (1.0 - fraction.clamp(0.0, 1.0)) * room;
            (right >= line).then_some((x + right - 1, top))
        })
        .collect();
    for pair in points.windows(2) {
        let ((newer_x, newer_y), (older_x, older_y)) = (pair[0], pair[1]);
        let at = |column: u32| {
            let progress = (column - older_x) as f32 / (newer_x - older_x) as f32;
            older_y + (newer_y - older_y) * progress
        };
        // Each column covers the rise to the next one, so steep parts stay
        // connected. A column is drawn once: a see-through line would show
        // a darker dot where two fills overlap.
        for column in older_x..newer_x {
            let (here, next) = (at(column), at(column + 1));
            let top = here.min(next).round() as u32;
            let bottom = here.max(next).round() as u32;
            canvas.fill(column, top, 1, bottom - top + line, color);
        }
    }
    if let Some((newest_x, newest_y)) = points.first() {
        canvas.fill(*newest_x, newest_y.round() as u32, 1, line, color);
    }
}

impl Canvas {
    /// Fills a rectangle, clipped to the canvas, over what is there at the
    /// color's alpha scaled by `alpha`.
    fn fill(&mut self, x: u32, y: u32, width: u32, height: u32, color: Rgba) {
        let alpha = f32::from(color[3]) / 255.0 * f32::from(self.alpha) / 255.0;
        let right = (x + width).min(self.width);
        let bottom = (y + height).min(self.height);
        for row in y.min(bottom)..bottom {
            let start = (row * self.width) as usize;
            for pixel in &mut self.pixels[start + x.min(right) as usize..start + right as usize] {
                *pixel = over(color, alpha, *pixel);
            }
        }
    }

    /// Draws the covered pixels of a glyph, each as a `scale`-sized square
    /// at the color's alpha scaled by its coverage.
    fn glyph(&mut self, font: &Font, ch: char, (x, y): (u32, u32), scale: u32, color: Rgba) {
        let width = font.width().max(1);
        for (at, &coverage) in font.glyph(ch).iter().enumerate().filter(|(_, c)| **c != 0) {
            let (column, row) = (at as u32 % width, at as u32 / width);
            let alpha = (u32::from(color[3]) * u32::from(coverage) / 255) as u8;
            let color = [color[0], color[1], color[2], alpha];
            self.fill(x + column * scale, y + row * scale, scale, scale, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_overlay_scale_has_a_font_size_and_a_whole_zoom() {
        let sizes: Vec<(u32, u32)> = [100, 125, 150, 200, 175]
            .into_iter()
            .map(overlay_size)
            .collect();
        assert_eq!(sizes, [(22, 1), (28, 1), (32, 1), (22, 2), (22, 1)]);
    }

    const BG: Rgba = [1, 2, 3, 200];
    const RED: Color = Color::Rgb(255, 0, 0);
    const RED_PIXEL: Rgba = [255, 0, 0, 255];
    const GRAY: Color = Color::Rgb(9, 9, 9);

    fn canvas(width: u16, height: u16, primitives: &[Primitive]) -> Canvas {
        let buffer = Buffer::empty(Rect::new(0, 0, width, height));
        draw(&buffer, primitives, &Fonts::embedded(), BG, Opacity::FULL)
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
        for (height, bold) in TERMINUS_HEIGHTS
            .into_iter()
            .flat_map(|h| [(h, true), (h, false)])
        {
            let fonts = Fonts::terminus(height, bold);
            for font in [&fonts.regular, &fonts.small] {
                for ch in needed.chars().chain("0123456789°—[]_".chars()) {
                    let font = if fonts.is_wide(ch) { &fonts.cjk } else { font };
                    assert!(font.contains(ch), "{height} {ch}");
                    assert!(font.glyph(ch).iter().any(|row| *row != 0), "{ch}");
                }
                assert!(font.glyph(' ').iter().all(|row| *row == 0));
            }
        }
    }

    #[test]
    fn terminus_normal_is_the_same_size_with_thinner_strokes() {
        let lit = |font: &Font| font.glyph('M').iter().filter(|c| **c != 0).count();
        for height in TERMINUS_HEIGHTS {
            let (bold, normal) = (
                Fonts::terminus(height, true),
                Fonts::terminus(height, false),
            );
            assert_eq!(normal.cell_width(), bold.cell_width());
            assert_eq!(normal.cell_height(), bold.cell_height());
            assert_eq!(normal.small.height(), bold.small.height());
            assert!(lit(&normal.regular) < lit(&bold.regular), "{height}");
            assert!(lit(&normal.small) < lit(&bold.small), "{height}");
        }
    }

    #[test]
    fn an_installed_font_gets_a_small_size_as_terminus_pairs_them() {
        // Consolas ships with every Windows.
        let bytes = std::fs::read(r"C:\Windows\Fonts\consola.ttf").expect("Consolas");
        for (height, small) in [(22, 16), (28, 20), (32, 24)] {
            let fonts = Fonts::installed(&bytes, height).unwrap();
            assert_eq!(fonts.regular.height(), height);
            assert_eq!(fonts.small.height(), small);
            assert_eq!(fonts.cjk.height(), 16);
        }
        assert!(Fonts::installed(b"not a font", 22).is_none());
    }

    #[test]
    fn larger_sizes_grow_the_cells_lines_and_bars_alike() {
        let sizes = |height| {
            let fonts = Fonts::terminus(height, true);
            let cell = (fonts.cell_width(), fonts.cell_height());
            let pixels = (fonts.line_strip(), fonts.bar_width(), fonts.bar_gap());
            (cell, fonts.small.height(), pixels)
        };
        assert_eq!(sizes(22), ((11, 24), 16, (2, 2, 1)));
        assert_eq!(sizes(28), ((14, 31), 20, (3, 3, 1)));
        assert_eq!(sizes(32), ((16, 35), 24, (3, 3, 1)));
        // Any other height is the default size.
        assert_eq!(sizes(40), sizes(22));
    }

    #[test]
    fn chinese_doubles_once_the_cells_fit_it() {
        let fonts = Fonts::terminus(32, true);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
        buffer.set_string(0, 0, "设", ratatui_core::style::Style::new().fg(RED));
        let canvas = draw(&buffer, &[], &fonts, BG, Opacity::FULL);
        // Unifont's doubled ascent (28) passes Terminus's (26): it starts at
        // the cell's top instead.
        let y = fonts
            .regular
            .ascent()
            .saturating_sub(2 * fonts.cjk.ascent());
        assert_glyph_at(&canvas, &fonts.cjk, '设', (0, y), 2);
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
        let canvas = draw(&buffer, &[], &fonts, BG, Opacity::FULL);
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
        let canvas = draw(&buffer, &[], &fonts, BG, Opacity::FULL);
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
            style: GraphStyle::Bars,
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
    fn line_graph_joins_the_values_without_filling_under_them() {
        let fonts = Fonts::embedded();
        let (right, bottom) = (fonts.cell_width(), fonts.cell_height());
        let graph = Primitive::Graph {
            area: Rect::new(0, 0, 1, 1),
            heights: vec![1.0, 0.0],
            color: RED,
            style: GraphStyle::Line,
        };
        let canvas = canvas(1, 1, &[graph]);
        let column = |x: u32| {
            (0..bottom)
                .filter(|y| canvas.pixel(x, *y) == RED_PIXEL)
                .count()
        };
        // Newest at the bottom right, the older one 3 px left at the top.
        assert_eq!(canvas.pixel(right - 1, bottom - 1), RED_PIXEL);
        assert_eq!(canvas.pixel(right - 1, 0), BG);
        assert_eq!(canvas.pixel(right - 4, 0), RED_PIXEL);
        assert_eq!(canvas.pixel(right - 4, bottom - 1), BG);
        assert!((right - 4..right).all(|x| column(x) > 0));
        assert_eq!(column(right - 5), 0);
    }

    fn red_in(canvas: &Canvas, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>) -> usize {
        xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
            .filter(|(x, y)| canvas.pixel(*x, *y) == RED_PIXEL)
            .count()
    }

    #[test]
    fn columns_spread_one_value_each_across_the_width() {
        let fonts = Fonts::embedded();
        let (width, height) = (2 * fonts.cell_width(), fonts.cell_height());
        let graph = |style| Primitive::Graph {
            area: Rect::new(0, 0, 2, 1),
            heights: vec![1.0, 0.0, 0.5, 0.0],
            color: RED,
            style,
        };
        let columns = canvas(2, 1, &[graph(GraphStyle::Columns)]);
        let quarter = width / 4;
        // Full height in the first quarter, half in the third, none between.
        assert_eq!(columns.pixel(0, 0), RED_PIXEL);
        assert_eq!(columns.pixel(0, height - 1), RED_PIXEL);
        assert_eq!(red_in(&columns, quarter..2 * quarter, 0..height), 0);
        assert_eq!(columns.pixel(2 * quarter, height - 1), RED_PIXEL);
        assert_eq!(columns.pixel(2 * quarter, height / 2 - 1), BG);
        // The gap after each column keeps neighbours apart.
        assert_eq!(columns.pixel(quarter - 1, height - 1), BG);
    }

    #[test]
    fn fill_sits_see_through_behind_the_text_of_its_row() {
        let fonts = Fonts::embedded();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));
        buffer[(0, 0)].set_char('g').set_fg(RED);
        let fill = Primitive::Fill {
            area: Rect::new(0, 0, 2, 1),
            segments: vec![(0.5, GRAY)],
        };
        let canvas = draw(&buffer, &[fill], &fonts, BG, Opacity::FULL);
        let half = fonts.cell_width();
        let left: Vec<Rgba> = (0..half)
            .flat_map(|x| (0..fonts.regular.height()).map(move |y| (x, y)))
            .map(|(x, y)| canvas.pixel(x, y))
            .collect();
        assert!(left.contains(&RED_PIXEL));
        // GRAY at 40% over BG, so what is behind shows through.
        assert!(left.iter().all(|p| *p == RED_PIXEL || *p == [5, 5, 6, 222]));
        assert_eq!(canvas.pixel(half, 0), BG);
        // The strip under the text stays clear, apart from the rows around.
        assert_eq!(canvas.pixel(0, fonts.cell_height() - 1), BG);
    }

    #[test]
    fn text_and_graph_opacities_apply_apart_and_not_to_the_background() {
        let fonts = Fonts::embedded();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));
        buffer[(0, 0)].set_char('g').set_fg(RED);
        let graph = Primitive::Graph {
            area: Rect::new(1, 0, 1, 1),
            heights: vec![1.0],
            color: RED,
            style: GraphStyle::Bars,
        };
        let clear = [0, 0, 0, 0];
        let opacity = Opacity {
            text: 128,
            graphs: 64,
        };
        let canvas = draw(&buffer, &[graph], &fonts, clear, opacity);
        let half_red = [255, 0, 0, 128];
        let (width, height) = (fonts.cell_width(), fonts.cell_height());
        let text: Vec<Rgba> = (0..width)
            .flat_map(|x| (0..height).map(move |y| (x, y)))
            .map(|(x, y)| canvas.pixel(x, y))
            .collect();
        assert!(text.contains(&half_red));
        assert!(text.iter().all(|p| *p == half_red || *p == clear));
        assert_eq!(canvas.pixel(2 * width - 1, height - 1), [255, 0, 0, 64]);
        assert_eq!(canvas.pixel(width, 0), clear);
    }

    #[test]
    fn a_large_number_is_text_for_opacity() {
        let fonts = Fonts::embedded();
        let buffer = Buffer::empty(Rect::new(0, 0, 2, 2));
        let large = Primitive::Text {
            area: Rect::new(0, 0, 2, 2),
            text: "8".into(),
            color: RED,
            size: TextSize::Large,
        };
        let opacity = Opacity {
            text: 128,
            graphs: 0,
        };
        let canvas = draw(&buffer, &[large], &fonts, [0, 0, 0, 0], opacity);
        assert!(canvas.pixels.contains(&[255, 0, 0, 128]));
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
        for (row, cells) in font.glyph(ch).chunks(font.width() as usize).enumerate() {
            for column in 0..font.width() {
                let expected = if cells[column as usize] != 0 {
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
                    style: GraphStyle::Line,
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
