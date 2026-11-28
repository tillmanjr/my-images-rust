//! One image window ("frame"): its state, geometry and drawing.

use crate::header::{self, ANTIQUE_WHITE, GRAY, TextEngine};
use crate::picture::{Picture, rgb};
use crate::platform;
use crate::settings::WindowPlacement;
use crate::sizing::{self, Rect, Size};
use crate::title::title_from_path;
use softbuffer::Surface;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::{Window, WindowButtons};

pub const BACKGROUND: [u8; 3] = [32, 32, 32];
/// Smallest bounding box a user can resize to, as in 1.1.2.
const MIN_BOX: f64 = 200.0;

pub struct Frame {
    pub window: Rc<Window>,
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    pub picture: Option<Picture>,
    /// Shown when there is no picture, e.g. "No images found in …".
    pub message: String,
    pub paused: bool,
    /// When the timer next moves this frame on; `None` while paused or in Ctrl mode.
    pub due: Option<Instant>,
    /// Largest size the window may take, in logical pixels.
    pub bounds: Size,
    pub ctrl_mode: bool,
    /// The inner size last requested by `refit`, in physical pixels.
    fitted: PhysicalSize<u32>,
    pub hovered: bool,
    pub cursor: (f64, f64),
    pub last_header_press: Option<(Instant, (f64, f64))>,
}

impl Frame {
    pub fn new(window: Rc<Window>, surface: Surface<OwnedDisplayHandle, Rc<Window>>, bounds: Size) -> Self {
        let fitted = window.inner_size();
        Self {
            window,
            surface,
            picture: None,
            message: String::new(),
            paused: false,
            due: None,
            bounds,
            ctrl_mode: false,
            fitted,
            hovered: false,
            cursor: (0.0, 0.0),
            last_header_press: None,
        }
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.picture.as_ref().map(|p| p.path.as_path())
    }

    pub fn title(&self) -> String {
        match &self.picture {
            Some(p) => title_from_path(&p.path),
            None => self.message.clone(),
        }
    }

    pub fn placement(&self) -> WindowPlacement {
        let pos = self.window.outer_position().unwrap_or_default();
        WindowPlacement { x: pos.x, y: pos.y, box_width: self.bounds.w, box_height: self.bounds.h }
    }

    fn outer_rect(&self) -> Rect {
        let pos = self.window.outer_position().unwrap_or_default();
        let size = self.window.outer_size();
        Rect { x: pos.x, y: pos.y, w: size.width as i32, h: size.height as i32 }
    }

    /// Reshapes the window to the current picture within `bounds`, keeping the corner
    /// nearest the screen edge in place.
    pub fn refit(&mut self, text: &mut TextEngine) {
        let scale = self.window.scale_factor();
        let old = self.outer_rect();
        let work_area = platform::work_area_of(&self.window).unwrap_or(Rect { x: 0, y: 0, w: 1920, h: 1080 });
        let bounds = Size {
            w: self.bounds.w.min(f64::from(work_area.w) / scale),
            h: self.bounds.h.min(f64::from(work_area.h) / scale),
        };
        let title = self.title();
        let fitted = match &self.picture {
            Some(p) => {
                let image = Size { w: f64::from(p.width()), h: f64::from(p.height()) };
                sizing::fit_window(bounds, image, |w| text.header_height(&title, w, scale))
            }
            // Nothing to show: keep the whole box so the message has room.
            None => bounds,
        };
        let w = (fitted.w * scale).round() as i32;
        let h = (fitted.h * scale).round() as i32;
        let r = sizing::reanchor(old, w, h, work_area);

        self.fitted = PhysicalSize::new(r.w as u32, r.h as u32);
        let _ = self.window.request_inner_size(self.fitted);
        self.window.set_outer_position(PhysicalPosition::new(r.x, r.y));
        self.window.set_title(&title);
        self.window.request_redraw();
    }

    /// Hold Ctrl: show a resizable border so the window can be moved and resized.
    pub fn enter_ctrl_mode(&mut self) {
        self.ctrl_mode = true;
        self.due = None;
        self.window.set_decorations(true);
        self.window.set_resizable(true);
        self.window.set_enabled_buttons(WindowButtons::empty());
        self.window.set_min_inner_size(Some(LogicalSize::new(MIN_BOX, MIN_BOX)));
        // Keep the image area the same size while the border is added.
        let _ = self.window.request_inner_size(self.fitted);
        self.window.request_redraw();
    }

    /// Ctrl released: a resize during Ctrl mode becomes the new bounding box.
    /// Returns whether the bounding box changed.
    pub fn exit_ctrl_mode(&mut self) -> bool {
        self.ctrl_mode = false;
        let inner = self.window.inner_size();
        let resized = inner.width.abs_diff(self.fitted.width) > 2 || inner.height.abs_diff(self.fitted.height) > 2;
        if resized {
            let logical: LogicalSize<f64> = inner.to_logical(self.window.scale_factor());
            self.bounds = Size { w: logical.width.max(MIN_BOX), h: logical.height.max(MIN_BOX) };
        }
        self.window.set_min_inner_size(None::<LogicalSize<f64>>);
        self.window.set_resizable(false);
        self.window.set_decorations(false);
        resized
    }

    pub fn header_height_px(&self, text: &mut TextEngine) -> f64 {
        let scale = self.window.scale_factor();
        let width = f64::from(self.window.inner_size().width) / scale;
        text.header_height(&self.title(), width, scale) * scale
    }

    pub fn in_header(&self, text: &mut TextEngine, y: f64) -> bool {
        y < self.header_height_px(text)
    }

    pub fn over_close_button(&self, x: f64, y: f64) -> bool {
        !self.ctrl_mode && header::hits_close_button(self.window.inner_size().width, self.window.scale_factor(), x, y)
    }

    pub fn redraw(&mut self, text: &mut TextEngine) {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        let scale = self.window.scale_factor();
        let title = self.title();
        let header_px = (self.header_height_px(text).round() as u32).min(size.height);
        let (paused, hovered, ctrl_mode) = (self.paused, self.hovered, self.ctrl_mode);

        if let Err(e) = self.surface.resize(w, h) {
            eprintln!("Surface resize failed: {e}");
            return;
        }
        let mut buffer = match self.surface.buffer_mut() {
            Ok(b) => b,
            Err(e) => {
                eprintln!("Surface buffer failed: {e}");
                return;
            }
        };
        buffer.fill(rgb(BACKGROUND));

        // The image fills the area under the header, letterboxed if the shapes differ
        // (which only happens while resizing in Ctrl mode).
        if let Some(picture) = self.picture.as_mut() {
            let area_w = size.width;
            let area_h = size.height - header_px;
            if area_w > 0 && area_h > 0 {
                let s = (f64::from(area_w) / f64::from(picture.width()))
                    .min(f64::from(area_h) / f64::from(picture.height()));
                let iw = ((f64::from(picture.width()) * s).round() as u32).clamp(1, area_w);
                let ih = ((f64::from(picture.height()) * s).round() as u32).clamp(1, area_h);
                let ox = (area_w - iw) / 2;
                let oy = header_px + (area_h - ih) / 2;
                let pixels = picture.scaled(iw, ih, BACKGROUND);
                for row in 0..ih {
                    let dst = ((oy + row) * size.width + ox) as usize;
                    let src = (row * iw) as usize;
                    buffer[dst..dst + iw as usize].copy_from_slice(&pixels[src..src + iw as usize]);
                }
            }
        }

        let color = if paused { GRAY } else { ANTIQUE_WHITE };
        let width_logical = f64::from(size.width) / scale;
        let header_rows = (header_px * size.width) as usize;
        text.draw(&mut buffer[..header_rows], size.width, &title, width_logical, scale, color);
        if hovered && !ctrl_mode {
            header::draw_close_button(&mut buffer[..header_rows], size.width, scale, ANTIQUE_WHITE);
        }

        if let Err(e) = buffer.present() {
            eprintln!("Present failed: {e}");
        }
    }
}
