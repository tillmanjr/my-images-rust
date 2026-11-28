//! The title area at the top of a frame: wrapped file-name text and the close button.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap};

// Logical pixels. 9.75 pt at 96 dpi is 13 px; the paddings follow 1.1.2's 18/6 layout.
const FONT_PX: f32 = 13.0;
const LINE_PX: f32 = 17.0;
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
    /// The family has no bold face (Microsoft Sans Serif doesn't), so bold is simulated
    /// by drawing each glyph twice, offset sideways, as GDI does.
    fake_bold: bool,
}

impl TextEngine {
    pub fn new() -> Self {
        let fonts = FontSystem::new();
        let has_family = |name: &str, bold_only: bool| {
            fonts.db().faces().any(|f| {
                f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) && (!bold_only || f.weight.0 >= 600)
            })
        };
        let family = TITLE_FONTS.iter().find(|name| has_family(name, false)).unwrap_or(&TITLE_FONTS[0]);
        let fake_bold = !has_family(family, true);
        Self { fonts, cache: SwashCache::new(), family: family.to_string(), fake_bold }
    }

    fn layout(&mut self, text: &str, width_logical: f64, scale: f64) -> Buffer {
        let scale = scale as f32;
        let metrics = Metrics::new(FONT_PX * scale, LINE_PX * scale);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(Wrap::WordOrGlyph);
        let text_w = ((width_logical - 2.0 * PAD_X).max(1.0) as f32) * scale;
        buffer.set_size(Some(text_w), None);
        let attrs = Attrs::new().family(Family::Name(&self.family)).weight(Weight::BOLD);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    /// Header height, in logical pixels, for a window `width_logical` wide.
    pub fn header_height(&mut self, text: &str, width_logical: f64, scale: f64) -> f64 {
        let lines = self.layout(text, width_logical, scale).layout_runs().count().max(1);
        PAD_TOP + lines as f64 * f64::from(LINE_PX) + PAD_BOTTOM
    }

    /// Draws `text` into a 0RGB pixel buffer `stride` pixels wide, over `background`.
    pub fn draw(
        &mut self,
        pixels: &mut [u32],
        stride: u32,
        text: &str,
        width_logical: f64,
        scale: f64,
        color: [u8; 3],
    ) {
        let mut buffer = self.layout(text, width_logical, scale);
        let ox = (PAD_X * scale).round() as i32;
        let oy = (PAD_TOP * scale).round() as i32;
        let rows = pixels.len() as i32 / stride as i32;
        let bold_offsets: &[i32] = if self.fake_bold { &[0, (scale.round() as i32).max(1)] } else { &[0] };

        // Glyph coverage is collected first and blended once, so the doubled strokes of
        // fake bold don't over-darken their anti-aliased edges.
        let mut coverage = vec![0u8; pixels.len()];
        let cosmic_color = Color::rgb(color[0], color[1], color[2]);
        buffer.draw(&mut self.fonts, &mut self.cache, cosmic_color, |x, y, w, h, c| {
            if c.a() == 0 {
                return;
            }
            for py in (oy + y)..(oy + y + h as i32) {
                for px in (ox + x)..(ox + x + w as i32) {
                    for dx in bold_offsets {
                        let px = px + dx;
                        if px < 0 || py < 0 || px >= stride as i32 || py >= rows {
                            continue;
                        }
                        let i = (py as u32 * stride + px as u32) as usize;
                        coverage[i] = coverage[i].max(c.a());
                    }
                }
            }
        });
        for (pixel, &a) in pixels.iter_mut().zip(&coverage) {
            if a > 0 {
                *pixel = blend(*pixel, color, u32::from(a));
            }
        }
    }
}

/// The close button's square, in physical pixels: centered in the header's right padding,
/// level with the first text line.
pub fn close_button_rect(window_w: u32, scale: f64) -> (i32, i32, i32) {
    let size = (CLOSE_SIZE * scale).round() as i32;
    let x = window_w as i32 - ((PAD_X * scale) / 2.0).round() as i32 - size / 2;
    let y = ((PAD_TOP + f64::from(LINE_PX) / 2.0) * scale).round() as i32 - size / 2;
    (x, y, size)
}

/// Generous hit area around the close button: the right padding, as tall as a one-line header.
pub fn hits_close_button(window_w: u32, scale: f64, x: f64, y: f64) -> bool {
    let left = f64::from(window_w) - PAD_X * scale;
    let bottom = (PAD_TOP + f64::from(LINE_PX) + PAD_BOTTOM) * scale;
    x >= left && y < bottom
}

pub fn draw_close_button(pixels: &mut [u32], stride: u32, scale: f64, color: [u8; 3]) {
    let (x0, y0, size) = close_button_rect(stride, scale);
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
