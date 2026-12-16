//! One image window ("frame"): its state, geometry and drawing.

use crate::header::{self, ANTIQUE_WHITE, GRAY, TextEngine};
use crate::library::{DEFAULT_FOLDER, same_folder};
use crate::picture::{Picture, rgb};
use crate::platform;
use crate::settings::WindowPlacement;
use crate::sizing::{self, Rect, Size};
use crate::title::{TitleRules, title_from_path};
use softbuffer::Surface;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::{CursorIcon, ResizeDirection, Window};

pub const BACKGROUND: [u8; 3] = [32, 32, 32];
/// Smallest bounding box a user can resize to, as in 1.1.2.
const MIN_BOX: f64 = 200.0;
/// How close to an edge (logical px) a Ctrl-mode drag resizes instead of moving.
const RESIZE_GRIP: f64 = 8.0;

/// An image being decoded for a frame.
pub struct Pending {
    /// The first candidate; usually the image that will be shown.
    pub target: Option<PathBuf>,
}

pub struct Frame {
    pub window: Rc<Window>,
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    pub picture: Option<Picture>,
    pub pending: Option<Pending>,
    /// The image folder (a subfolder of `images\`) this window takes its images from.
    pub folder: String,
    /// The folder's own title rules; `None` uses the default rule.
    pub title_rules: Option<Rc<TitleRules>>,
    /// Whether the window has been made visible; it stays hidden until its first image
    /// is ready.
    visible: bool,
    /// Shown when there is no picture, e.g. "No images found in …".
    pub message: String,
    pub paused: bool,
    /// When the timer next moves this frame on; `None` while paused or in Ctrl mode.
    pub due: Option<Instant>,
    /// Largest size the window may take, in logical pixels.
    pub bounds: Size,
    pub ctrl_mode: bool,
    /// Depth in its layout's stack (1 = front), for slotting it in when it first appears.
    pub stack: Option<u32>,
    /// The top-left corner the user placed the window at, in physical pixels. Each refit
    /// puts the window here, moving it only as far as needed to stay on screen; a later
    /// image that fits goes back here. `None` until the window first has a position.
    home: Option<PhysicalPosition<i32>>,
    /// The inner size last requested by `refit`, in physical pixels.
    fitted: PhysicalSize<u32>,
    pub cursor: (f64, f64),
}

impl Frame {
    pub fn new(
        window: Rc<Window>,
        surface: Surface<OwnedDisplayHandle, Rc<Window>>,
        bounds: Size,
        folder: String,
        home: Option<PhysicalPosition<i32>>,
    ) -> Self {
        let fitted = window.inner_size();
        Self {
            window,
            surface,
            picture: None,
            pending: None,
            folder,
            title_rules: None,
            visible: false,
            stack: None,
            message: String::new(),
            paused: false,
            due: None,
            bounds,
            ctrl_mode: false,
            home,
            fitted,
            cursor: (0.0, 0.0),
        }
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.picture.as_ref().map(|p| p.path.as_path())
    }

    /// The image this frame is showing, or about to show once decoding finishes.
    pub fn heading_to(&self) -> Option<&Path> {
        match &self.pending {
            Some(Pending { target: Some(target) }) => Some(target),
            _ => self.current_path(),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn show(&mut self) {
        if !self.visible {
            self.visible = true;
            self.window.set_visible(true);
        }
    }

    /// The folder name shown above the title; none for the default folder.
    pub fn folder_label(&self) -> Option<&str> {
        (!same_folder(&self.folder, DEFAULT_FOLDER)).then_some(self.folder.as_str())
    }

    pub fn title(&self) -> String {
        match &self.picture {
            Some(p) => title_from_path(&p.path, self.title_rules.as_deref()),
            None => self.message.clone(),
        }
    }

    pub fn placement(&self) -> WindowPlacement {
        let pos = self.home();
        let image = self.current_path().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let folder = (!same_folder(&self.folder, DEFAULT_FOLDER)).then(|| self.folder.clone());
        WindowPlacement { x: pos.x, y: pos.y, box_width: self.bounds.w, box_height: self.bounds.h, folder, image }
    }

    /// The user's top-left for the window; its current position if it has none yet.
    fn home(&self) -> PhysicalPosition<i32> {
        self.home.unwrap_or_else(|| self.window.outer_position().unwrap_or_default())
    }

    /// Reshapes the window to the current picture within `bounds`, at the user's top-left
    /// corner, moved only as far as needed to keep it inside its monitor's work area.
    pub fn refit(&mut self, text: &mut TextEngine) {
        // While Ctrl is held the user is placing the window, so where it is now is home.
        if self.ctrl_mode || self.home.is_none() {
            self.home = self.window.outer_position().ok();
        }
        let home = self.home();
        let scale = self.window.scale_factor();
        let size = self.window.outer_size();
        let at_home = Rect { x: home.x, y: home.y, w: size.width as i32, h: size.height as i32 };
        let work_area = platform::work_area_near(at_home).unwrap_or(Rect { x: 0, y: 0, w: 1920, h: 1080 });
        let bounds = Size {
            w: self.bounds.w.min(f64::from(work_area.w) / scale),
            h: self.bounds.h.min(f64::from(work_area.h) / scale),
        };
        let title = self.title();
        let folder = self.folder_label().map(str::to_owned);
        let fitted = match &self.picture {
            Some(p) => {
                let image = Size { w: f64::from(p.width()), h: f64::from(p.height()) };
                sizing::fit_window(bounds, image, |w| text.header_height(folder.as_deref(), &title, w, scale))
            }
            // Nothing to show: keep the whole box so the message has room.
            None => bounds,
        };
        let w = (fitted.w * scale).round() as i32;
        let h = (fitted.h * scale).round() as i32;
        let r = sizing::clamp_into(Rect { x: home.x, y: home.y, w, h }, work_area);

        self.fitted = PhysicalSize::new(r.w as u32, r.h as u32);
        let _ = self.window.request_inner_size(self.fitted);
        self.window.set_outer_position(PhysicalPosition::new(r.x, r.y));
        self.window.set_title(&title);
        self.window.request_redraw();
    }

    /// Hold Ctrl: the window stays borderless but shows an outline and the close button;
    /// dragging moves it and dragging an edge resizes it.
    pub fn enter_ctrl_mode(&mut self) {
        self.ctrl_mode = true;
        self.due = None;
        self.window.set_resizable(true);
        self.window.set_min_inner_size(Some(LogicalSize::new(MIN_BOX, MIN_BOX)));
        self.update_cursor_icon();
        self.window.request_redraw();
    }

    /// Ctrl released: a resize during Ctrl mode becomes the new bounding box.
    /// Returns whether the bounding box changed.
    pub fn exit_ctrl_mode(&mut self) -> bool {
        self.ctrl_mode = false;
        // Wherever the user left the window (moved, or resized from the top or left edge)
        // is its new top-left.
        self.home = self.window.outer_position().ok();
        let inner = self.window.inner_size();
        let resized = inner.width.abs_diff(self.fitted.width) > 2 || inner.height.abs_diff(self.fitted.height) > 2;
        if resized {
            let logical: LogicalSize<f64> = inner.to_logical(self.window.scale_factor());
            self.bounds = Size { w: logical.width.max(MIN_BOX), h: logical.height.max(MIN_BOX) };
        }
        self.window.set_min_inner_size(None::<LogicalSize<f64>>);
        self.window.set_resizable(false);
        self.window.set_cursor(CursorIcon::Default);
        resized
    }

    pub fn header_height_px(&self, text: &mut TextEngine) -> f64 {
        let scale = self.window.scale_factor();
        let width = f64::from(self.window.inner_size().width) / scale;
        text.header_height(self.folder_label(), &self.title(), width, scale) * scale
    }

    pub fn in_header(&self, text: &mut TextEngine, y: f64) -> bool {
        y < self.header_height_px(text)
    }

    pub fn over_close_button(&self, x: f64, y: f64) -> bool {
        self.ctrl_mode && header::hits_close_button(self.window.inner_size().width, self.window.scale_factor(), self.folder_label(), x, y)
    }

    /// In Ctrl mode, the edge or corner under the cursor, for resizing.
    pub fn resize_edge(&self) -> Option<ResizeDirection> {
        let size = self.window.inner_size();
        let grip = RESIZE_GRIP * self.window.scale_factor();
        let (x, y) = self.cursor;
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let (left, right, top, bottom) = (x < grip, x >= w - grip, y < grip, y >= h - grip);
        Some(match (left, right, top, bottom) {
            (true, _, true, _) => ResizeDirection::NorthWest,
            (_, true, true, _) => ResizeDirection::NorthEast,
            (true, _, _, true) => ResizeDirection::SouthWest,
            (_, true, _, true) => ResizeDirection::SouthEast,
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            (_, _, _, true) => ResizeDirection::South,
            _ => return None,
        })
    }

    pub fn update_cursor_icon(&self) {
        if !self.ctrl_mode {
            return;
        }
        let icon = match self.resize_edge() {
            Some(ResizeDirection::East | ResizeDirection::West) => CursorIcon::EwResize,
            Some(ResizeDirection::North | ResizeDirection::South) => CursorIcon::NsResize,
            Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => CursorIcon::NwseResize,
            Some(ResizeDirection::NorthEast | ResizeDirection::SouthWest) => CursorIcon::NeswResize,
            None if self.over_close_button(self.cursor.0, self.cursor.1) => CursorIcon::Default,
            None => CursorIcon::Move,
        };
        self.window.set_cursor(icon);
    }

    pub fn redraw(&mut self, text: &mut TextEngine) {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        let scale = self.window.scale_factor();
        let title = self.title();
        let folder = self.folder_label().map(str::to_owned);
        let folder = folder.as_deref();
        let header_px = (self.header_height_px(text).round() as u32).min(size.height);
        let (paused, ctrl_mode) = (self.paused, self.ctrl_mode);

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
        text.draw(&mut buffer[..header_rows], size.width, folder, &title, width_logical, scale, color);
        if ctrl_mode {
            header::draw_close_button(&mut buffer[..header_rows], size.width, scale, folder, ANTIQUE_WHITE);
            draw_outline(&mut buffer, size.width, size.height, scale);
        }

        if let Err(e) = buffer.present() {
            eprintln!("Present failed: {e}");
        }
    }
}

/// Ctrl mode's cue that the window can be moved and resized: a thin AntiqueWhite outline.
fn draw_outline(pixels: &mut [u32], w: u32, h: u32, scale: f64) {
    let t = (scale.round() as u32).max(1).min(w / 2).min(h / 2);
    let color = rgb(ANTIQUE_WHITE);
    for y in 0..h {
        let edge_row = y < t || y >= h - t;
        for x in 0..w {
            if edge_row || x < t || x >= w - t {
                pixels[(y * w + x) as usize] = color;
            }
        }
    }
}
