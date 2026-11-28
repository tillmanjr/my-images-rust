//! The small window that asks for a layout name, when saving or renaming a layout.

use crate::frame::BACKGROUND;
use crate::header::{ANTIQUE_WHITE, GRAY, TextEngine};
use crate::icon_art;
use crate::layouts::clean_name;
use crate::picture::rgb;
use crate::platform;
use softbuffer::Surface;
use std::num::NonZeroU32;
use std::rc::Rc;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::KeyEvent;
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Icon, Window, WindowButtons, WindowLevel};

const WIDTH: f64 = 380.0;
const HEIGHT: f64 = 120.0;
const PAD: f64 = 16.0;
const FIELD_TOP: f64 = 38.0;
const FIELD_HEIGHT: f64 = 28.0;
const MAX_LEN: usize = 60;

const FIELD_BG: [u8; 3] = [52, 52, 52];
const FIELD_BORDER: [u8; 3] = [110, 110, 110];
const SELECTION: [u8; 3] = [60, 84, 120];

pub enum PromptKind {
    Save,
    Rename { from: String },
}

pub enum PromptResult {
    Pending,
    Submit(String),
    Cancel,
}

pub struct Prompt {
    pub window: Rc<Window>,
    pub kind: PromptKind,
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    value: String,
    /// The suggested name is selected: the first character typed replaces it.
    selected: bool,
    existing: Vec<String>,
    modifiers: ModifiersState,
}

impl Prompt {
    pub fn open(
        event_loop: &ActiveEventLoop,
        context: &softbuffer::Context<OwnedDisplayHandle>,
        kind: PromptKind,
        suggestion: String,
        existing: Vec<String>,
    ) -> Result<Self, String> {
        let title = match kind {
            PromptKind::Save => "Save layout",
            PromptKind::Rename { .. } => "Rename layout",
        };
        let mut attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::CLOSE)
            .with_window_icon(Icon::from_rgba(icon_art::rgba(32), 32, 32).ok())
            .with_window_level(WindowLevel::AlwaysOnTop);
        if let Some(monitor) = event_loop.primary_monitor() {
            let scale = monitor.scale_factor();
            let (mw, mh) = (f64::from(monitor.size().width), f64::from(monitor.size().height));
            let pos = monitor.position();
            attrs = attrs.with_position(PhysicalPosition::new(
                pos.x + ((mw - WIDTH * scale) / 2.0) as i32,
                pos.y + ((mh - HEIGHT * scale) / 2.5) as i32,
            ));
        }
        let window = Rc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
        let surface = Surface::new(context, window.clone()).map_err(|e| e.to_string())?;
        window.focus_window();
        Ok(Self {
            window,
            kind,
            surface,
            value: suggestion,
            selected: true,
            existing,
            modifiers: ModifiersState::empty(),
        })
    }

    pub fn set_modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// Inserts `text` at the end, replacing the selection. Runs of whitespace, such as a
    /// pasted line break, become a single space.
    fn insert(&mut self, text: &str) {
        if text.chars().all(|c| c.is_control() && !c.is_whitespace()) {
            return;
        }
        if self.selected {
            self.value.clear();
            self.selected = false;
        }
        for c in text.chars().filter(|c| c.is_whitespace() || !c.is_control()) {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == ' ' && self.value.ends_with(' ') {
                continue;
            }
            if self.value.chars().count() < MAX_LEN {
                self.value.push(c);
            }
        }
    }

    pub fn key(&mut self, event: &KeyEvent) -> PromptResult {
        if !event.state.is_pressed() {
            return PromptResult::Pending;
        }
        // AltGr arrives as Ctrl+Alt and types characters, so it doesn't count as Ctrl.
        let ctrl = self.modifiers.control_key() && !self.modifiers.alt_key();
        let paste = (ctrl && event.physical_key == PhysicalKey::Code(KeyCode::KeyV))
            || (self.modifiers.shift_key() && event.logical_key == Key::Named(NamedKey::Insert));
        if paste {
            if let Some(text) = platform::clipboard_text() {
                self.insert(&text);
                self.window.request_redraw();
            }
            return PromptResult::Pending;
        }
        if ctrl {
            if event.physical_key == PhysicalKey::Code(KeyCode::KeyA) {
                self.selected = !self.value.is_empty();
                self.window.request_redraw();
            }
            // Other Ctrl combinations don't type anything.
            return PromptResult::Pending;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Enter) => {
                return match self.evaluate().0 {
                    Some(name) => PromptResult::Submit(name),
                    None => PromptResult::Pending,
                };
            }
            Key::Named(NamedKey::Escape) => return PromptResult::Cancel,
            Key::Named(NamedKey::Backspace) => {
                if self.selected {
                    self.value.clear();
                } else {
                    self.value.pop();
                }
                self.selected = false;
            }
            _ => {
                let typed = event.text.as_deref().unwrap_or("");
                if typed.chars().all(char::is_control) {
                    return PromptResult::Pending;
                }
                self.insert(typed);
            }
        }
        self.window.request_redraw();
        PromptResult::Pending
    }

    /// The name Enter would submit (if any is acceptable), and the hint shown under the field.
    fn evaluate(&self) -> (Option<String>, String) {
        let name = clean_name(&self.value);
        let taken = |name: &str| self.existing.iter().find(|e| e.eq_ignore_ascii_case(name));
        match (&self.kind, name) {
            (PromptKind::Save, None) => (None, "Type a name for this layout".into()),
            (PromptKind::Save, Some(name)) => {
                let hint = match taken(&name) {
                    Some(existing) => format!("Replaces the saved layout \u{201c}{existing}\u{201d}"),
                    None => "Enter to save, Esc to cancel".into(),
                };
                (Some(name), hint)
            }
            (PromptKind::Rename { .. }, None) => (None, "Type a new name".into()),
            (PromptKind::Rename { from }, Some(name)) if name == *from => (None, "Type a new name".into()),
            (PromptKind::Rename { from }, Some(name)) => match taken(&name) {
                // Renaming onto another layout would overwrite it, so it isn't allowed.
                // A change of case only (same layout) is fine.
                Some(existing) if !existing.eq_ignore_ascii_case(from) => {
                    (None, format!("\u{201c}{existing}\u{201d} already exists"))
                }
                _ => (Some(name), "Enter to rename, Esc to cancel".into()),
            },
        }
    }

    pub fn redraw(&mut self, text: &mut TextEngine) {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        let scale = self.window.scale_factor();
        let px = |v: f64| (v * scale).round() as i32;
        let hint = self.evaluate().1;
        let label = match &self.kind {
            PromptKind::Save => "Layout name:".to_string(),
            PromptKind::Rename { from } => format!("New name for \u{201c}{from}\u{201d}:"),
        };
        let text_w = text.line_width(&self.value, scale);
        let line_h = TextEngine::line_height_px(scale);

        if self.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = self.surface.buffer_mut() else { return };
        let stride = size.width;
        buffer.fill(rgb(BACKGROUND));

        text.draw_at(&mut buffer, stride, &label, (px(PAD), px(14.0)), None, scale, ANTIQUE_WHITE);

        let field = (px(PAD), px(FIELD_TOP), size.width as i32 - 2 * px(PAD), px(FIELD_HEIGHT));
        fill_rect(&mut buffer, stride, field, FIELD_BORDER);
        let inner = (field.0 + 1, field.1 + 1, field.2 - 2, field.3 - 2);
        fill_rect(&mut buffer, stride, inner, FIELD_BG);

        let text_x = field.0 + px(6.0);
        let text_y = field.1 + ((f64::from(field.3) - line_h) / 2.0).round() as i32;
        if self.selected && !self.value.is_empty() {
            fill_rect(&mut buffer, stride, (text_x - 1, text_y, text_w.ceil() as i32 + 2, line_h as i32), SELECTION);
        }
        text.draw_at(&mut buffer, stride, &self.value, (text_x, text_y), None, scale, ANTIQUE_WHITE);
        if !self.selected {
            let caret_x = text_x + text_w.round() as i32 + 1;
            fill_rect(&mut buffer, stride, (caret_x, text_y + 1, px(1.0).max(1), line_h as i32 - 2), ANTIQUE_WHITE);
        }

        text.draw_at(&mut buffer, stride, &hint, (px(PAD), px(FIELD_TOP + FIELD_HEIGHT + 12.0)), None, scale, GRAY);
        let _ = buffer.present();
    }
}

fn fill_rect(pixels: &mut [u32], stride: u32, (x, y, w, h): (i32, i32, i32, i32), color: [u8; 3]) {
    let rows = pixels.len() as i32 / stride as i32;
    let color = rgb(color);
    for py in y.max(0)..(y + h).min(rows) {
        for px in x.max(0)..(x + w).min(stride as i32) {
            pixels[(py as u32 * stride + px as u32) as usize] = color;
        }
    }
}
