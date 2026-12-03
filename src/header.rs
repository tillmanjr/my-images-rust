//! The title area at the top of a frame: the image folder's name in small type (left
//! out for the default folder), the wrapped file-name text under it, and the close button.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};

// Logical pixels. 9.75 pt at 96 dpi is 13 px; the paddings follow 1.1.2's 18/6 layout.
const FONT_PX: f32 = 13.0;
const LINE_PX: f32 = 17.0;
// The folder line: about half a title line, so the header reads as one and a half lines.
const FOLDER_FONT_PX: f32 = 9.0;
const FOLDER_LINE_PX: f32 = 10.0;
pub const PAD_X: f64 = 18.0;
const PAD_TOP: f64 = 6.0;
const PAD_BOTTOM: f64 = 7.0;
const CLOSE_SIZE: f64 = 8.0;

pub const ANTIQUE_WHITE: [u8; 3] = [250, 235, 215];
pub const GRAY: [u8; 3] = [128, 128, 128];

/// Title fonts in order of preference; the first installed one is used. 1.1.2 asked for
/// Monospac821 BT, but on machines without it WinForms showed Microsoft Sans Serif,
/// which is the look being kept.
const TITLE_FONTS: &[&str] = &["Microsoft Sans Serif", "Segoe UI"];

pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
    family: String,
}

impl TextEngine {
    pub fn new() -> Self {
        let fonts = FontSystem::new();
        let installed = |name: &&&str| {
            fonts.db().faces().any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
        };
        let family = TITLE_FONTS.iter().find(installed).unwrap_or(&TITLE_FONTS[0]).to_string();
        Self { fonts, cache: SwashCache::new(), family }
    }

    /// Lays out `text` wrapped to `wrap_px` physical pixels (or unwrapped for `None`).
    fn layout(&mut self, text: &str, wrap_px: Option<f32>, scale: f64) -> Buffer {
        self.layout_sized(text, wrap_px, scale, FONT_PX, LINE_PX)
    }

    fn layout_sized(&mut self, text: &str, wrap_px: Option<f32>, scale: f64, font_px: f32, line_px: f32) -> Buffer {
        let scale = scale as f32;
        let metrics = Metrics::new(font_px * scale, line_px * scale);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(if wrap_px.is_some() { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(wrap_px.map(|w| w.max(1.0)), None);
        let attrs = Attrs::new().family(Family::Name(&self.family));
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    fn header_wrap_px(width_logical: f64, scale: f64) -> Option<f32> {
        Some(((width_logical - 2.0 * PAD_X) * scale) as f32)
    }

    /// Header height, in logical pixels, for a window `width_logical` wide with title `text`
    /// and, if given, a folder line.
    pub fn header_height(&mut self, folder: Option<&str>, text: &str, width_logical: f64, scale: f64) -> f64 {
        let wrap = Self::header_wrap_px(width_logical, scale);
        let lines = self.layout(text, wrap, scale).layout_runs().count().max(1);
        PAD_TOP + folder_line_px(folder) + lines as f64 * f64::from(LINE_PX) + PAD_BOTTOM
    }

    /// Draws a frame's header text into the header rows of a 0RGB pixel buffer `stride`
    /// wide: `folder`, if given, on one small line (cut off at the text width), and
    /// `title` wrapped below.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        pixels: &mut [u32],
        stride: u32,
        folder: Option<&str>,
        title: &str,
        width_logical: f64,
        scale: f64,
        color: [u8; 3],
    ) {
        let wrap = Self::header_wrap_px(width_logical, scale);
        let x = (PAD_X * scale).round() as i32;
        let right = stride as i32 - x;
        if let Some(folder) = folder {
            let folder_buffer = self.layout_sized(folder, None, scale, FOLDER_FONT_PX, FOLDER_LINE_PX);
            self.paint(folder_buffer, pixels, stride, (x, (PAD_TOP * scale).round() as i32), right, color);
        }
        let title_top = ((PAD_TOP + folder_line_px(folder)) * scale).round() as i32;
        self.draw_at(pixels, stride, title, (x, title_top), wrap, scale, color);
    }

    /// Width of one unwrapped line of `text`, in physical pixels.
    pub fn line_width(&mut self, text: &str, scale: f64) -> f64 {
        let buffer = self.layout(text, None, scale);
        buffer.layout_runs().map(|run| f64::from(run.line_w)).fold(0.0, f64::max)
    }

    pub fn line_height_px(scale: f64) -> f64 {
        f64::from(LINE_PX) * scale
    }

    /// Draws `text` with its top-left at `origin` (physical pixels), clipped to the buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_at(
        &mut self,
        pixels: &mut [u32],
        stride: u32,
        text: &str,
        origin: (i32, i32),
        wrap_px: Option<f32>,
        scale: f64,
        color: [u8; 3],
    ) {
        let buffer = self.layout(text, wrap_px, scale);
        self.paint(buffer, pixels, stride, origin, stride as i32, color);
    }

    /// Draws laid-out text with its top-left at `origin`, clipped to the buffer and to
    /// columns left of `right` (physical pixels).
    fn paint(&mut self, mut buffer: Buffer, pixels: &mut [u32], stride: u32, origin: (i32, i32), right: i32, color: [u8; 3]) {
        let (ox, oy) = origin;
        let rows = pixels.len() as i32 / stride as i32;
        let right = right.min(stride as i32);
        let cosmic_color = Color::rgb(color[0], color[1], color[2]);
        buffer.draw(&mut self.fonts, &mut self.cache, cosmic_color, |x, y, w, h, c| {
            let a = u32::from(c.a());
            if a == 0 {
                return;
            }
            for py in (oy + y)..(oy + y + h as i32) {
                for px in (ox + x)..(ox + x + w as i32) {
                    if px < 0 || py < 0 || px >= right || py >= rows {
                        continue;
                    }
                    let i = (py as u32 * stride + px as u32) as usize;
                    pixels[i] = blend(pixels[i], color, a);
                }
            }
        });
    }
}

/// Height of the folder line, in logical pixels: none without a folder to show.
fn folder_line_px(folder: Option<&str>) -> f64 {
    if folder.is_some() { f64::from(FOLDER_LINE_PX) } else { 0.0 }
}

/// Height of the header's first line: the folder line if shown, else the title's first line.
fn first_line_px(folder: Option<&str>) -> f64 {
    if folder.is_some() { f64::from(FOLDER_LINE_PX) } else { f64::from(LINE_PX) }
}

/// The close button's square, in physical pixels: centered in the header's right padding,
/// level with the header's first line.
pub fn close_button_rect(window_w: u32, scale: f64, folder: Option<&str>) -> (i32, i32, i32) {
    let size = (CLOSE_SIZE * scale).round() as i32;
    let x = window_w as i32 - ((PAD_X * scale) / 2.0).round() as i32 - size / 2;
    let y = ((PAD_TOP + first_line_px(folder) / 2.0) * scale).round() as i32 - size / 2;
    (x, y, size)
}

/// Generous hit area around the close button: the right padding, down to the bottom of
/// the header's first line plus the bottom padding.
pub fn hits_close_button(window_w: u32, scale: f64, folder: Option<&str>, x: f64, y: f64) -> bool {
    let left = f64::from(window_w) - PAD_X * scale;
    let bottom = (PAD_TOP + first_line_px(folder) + PAD_BOTTOM) * scale;
    x >= left && y < bottom
}

pub fn draw_close_button(pixels: &mut [u32], stride: u32, scale: f64, folder: Option<&str>, color: [u8; 3]) {
    let (x0, y0, size) = close_button_rect(stride, scale, folder);
    let rows = pixels.len() as i32 / stride as i32;
    let thickness = (1.5 * scale).max(1.0);
    // Two diagonals, anti-aliased by distance from each line.
    for py in (y0 - 1)..=(y0 + size + 1) {
        for px in (x0 - 1)..=(x0 + size + 1) {
            if px < 0 || py < 0 || px >= stride as i32 || py >= rows {
                continue;
            }
            let (fx, fy) = (f64::from(px - x0) + 0.5, f64::from(py - y0) + 0.5);
            let s = f64::from(size);
            if fx < -0.5 || fy < -0.5 || fx > s + 0.5 || fy > s + 0.5 {
                continue;
            }
            let d1 = (fx - fy).abs() / std::f64::consts::SQRT_2;
            let d2 = (fx + fy - s).abs() / std::f64::consts::SQRT_2;
            let d = d1.min(d2);
            let coverage = (thickness / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            if coverage > 0.0 {
                let i = (py as u32 * stride + px as u32) as usize;
                pixels[i] = blend(pixels[i], color, (coverage * 255.0) as u32);
            }
        }
    }
}

fn blend(dst: u32, src: [u8; 3], a: u32) -> u32 {
    let ch = |shift: u32, s: u8| {
        let d = (dst >> shift) & 0xff;
        (u32::from(s) * a + d * (255 - a) + 127) / 255
    };
    (ch(16, src[0]) << 16) | (ch(8, src[1]) << 8) | ch(0, src[2])
}
