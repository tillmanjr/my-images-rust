//! Decoding an image file and scaling it for display.

use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::path::{Path, PathBuf};

/// A decoded image, in RGBA8, held only while a frame shows it.
pub struct Picture {
    pub path: PathBuf,
    source: Image<'static>,
    /// The last scaled result, packed as 0RGB over the background, reused across redraws.
    scaled: Option<Scaled>,
}

struct Scaled {
    w: u32,
    h: u32,
    pixels: Vec<u32>,
}

impl Picture {
    /// Decodes `path`, applying EXIF orientation. Images larger than `max_w` x `max_h`
    /// (the largest monitor) are reduced right away, since no window can be bigger.
    pub fn load(path: &Path, max_w: u32, max_h: u32) -> Result<Self, String> {
        let mut decoder = ImageReader::open(path)
            .map_err(|e| e.to_string())?
            .with_guessed_format()
            .map_err(|e| e.to_string())?
            .into_decoder()
            .map_err(|e| e.to_string())?;
        let orientation = decoder.orientation().map_err(|e| e.to_string())?;
        let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        img.apply_orientation(orientation);

        let rgba = img.into_rgba8();
        let (w, h) = rgba.dimensions();
        let mut source = Image::from_vec_u8(w, h, rgba.into_raw(), PixelType::U8x4).map_err(|e| e.to_string())?;

        let scale = (f64::from(max_w) / f64::from(w)).min(f64::from(max_h) / f64::from(h));
        if scale < 1.0 {
            let nw = ((f64::from(w) * scale).round() as u32).max(1);
            let nh = ((f64::from(h) * scale).round() as u32).max(1);
            source = resize(&source, nw, nh)?;
        }
        Ok(Self { path: path.to_path_buf(), source, scaled: None })
    }

    pub fn width(&self) -> u32 {
        self.source.width()
    }

    pub fn height(&self) -> u32 {
        self.source.height()
    }

    /// The image scaled to exactly `w` x `h`, composited over `background`.
    pub fn scaled(&mut self, w: u32, h: u32, background: [u8; 3]) -> &[u32] {
        let fresh = self.scaled.as_ref().is_some_and(|s| s.w == w && s.h == h);
        if !fresh {
            let pixels = match resize(&self.source, w, h) {
                Ok(img) => pack_over(img.buffer(), background),
                Err(e) => {
                    eprintln!("Resize failed for {}: {e}", self.path.display());
                    vec![rgb(background); (w * h) as usize]
                }
            };
            self.scaled = Some(Scaled { w, h, pixels });
        }
        &self.scaled.as_ref().expect("just set").pixels
    }
}

fn resize(src: &Image<'static>, w: u32, h: u32) -> Result<Image<'static>, String> {
    let mut dst = Image::new(w.max(1), h.max(1), PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    Resizer::new().resize(src, &mut dst, &options).map_err(|e| e.to_string())?;
    Ok(dst)
}

fn pack_over(rgba: &[u8], bg: [u8; 3]) -> Vec<u32> {
    rgba.chunks_exact(4)
        .map(|p| {
            let a = u32::from(p[3]);
            let mix = |c: u8, b: u8| ((u32::from(c) * a + u32::from(b) * (255 - a) + 127) / 255) as u8;
            rgb([mix(p[0], bg[0]), mix(p[1], bg[1]), mix(p[2], bg[2])])
        })
        .collect()
}

pub fn rgb([r, g, b]: [u8; 3]) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}
