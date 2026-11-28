//! The application: owns the image library, the frames, and the event loop handlers.

use crate::frame::Frame;
use crate::header::TextEngine;
use crate::library::Library;
use crate::picture::Picture;
use crate::platform;
use crate::settings::{DEFAULT_BOX, Settings, SettingsFile, WindowPlacement};
use crate::sizing::{self, Rect, Size};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{WindowId, WindowLevel};

#[derive(Debug)]
pub enum UserEvent {
    ImagesChanged,
}

/// Wait this long after the last folder change before rescanning, so a burst of
/// changes (copying many files) causes one rescan.
const RESCAN_DELAY: Duration = Duration::from_millis(400);
/// Ctrl+N places the new window this far (logical px) down and right of the current one.
const NEW_WINDOW_OFFSET: f64 = 30.0;

pub struct App {
    home: PathBuf,
    settings_file: SettingsFile,
    settings: Settings,
    library: Library,
    text: TextEngine,
    proxy: EventLoopProxy<UserEvent>,
    context: Option<softbuffer::Context<OwnedDisplayHandle>>,
    frames: HashMap<WindowId, Frame>,
    /// Files that failed to decode since the last rescan; skipped when choosing images.
    failed: HashSet<PathBuf>,
    /// The largest monitor; decoded images are reduced to this right away.
    max_image: (u32, u32),
    watcher: Option<RecommendedWatcher>,
    watching_images: bool,
    rescan_at: Option<Instant>,
    started: bool,
}

/// How to pick the image a frame moves to.
#[derive(Clone, Copy)]
enum Step {
    /// Manual next: the true next image, duplicates allowed.
    Next,
    /// Manual previous.
    Previous,
    /// Timer (or a new window): the next image not showing in any other window.
    NextUnshown,
}

impl App {
    pub fn new(home: PathBuf, proxy: EventLoopProxy<UserEvent>) -> Self {
        let settings_file = SettingsFile::new(&home);
        let settings = settings_file.load();
        let library = Library::new(home.join("images"));
        Self {
            home,
            settings_file,
            settings,
            library,
            text: TextEngine::new(),
            proxy,
            context: None,
            frames: HashMap::new(),
            failed: HashSet::new(),
            max_image: (3840, 2160),
            watcher: None,
            watching_images: false,
            rescan_at: None,
            started: false,
        }
    }

    fn interval(&self) -> Duration {
        Duration::from_secs(self.settings.interval_secs.max(1))
    }

    fn open_frame(&mut self, event_loop: &ActiveEventLoop, placement: Option<WindowPlacement>, after: Option<PathBuf>) {
        let Some(context) = &self.context else { return };
        let bounds = placement
            .as_ref()
            .map(|p| Size { w: p.box_width, h: p.box_height })
            .unwrap_or(Size { w: DEFAULT_BOX, h: DEFAULT_BOX });

        let mut attrs = winit::window::Window::default_attributes()
            .with_title("My Images")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(bounds.w, bounds.h));
        if let Some(p) = &placement {
            // A monitor that is no longer connected: move onto the nearest one.
            let r = Rect { x: p.x, y: p.y, w: bounds.w as i32, h: bounds.h as i32 };
            let r = platform::work_area_near(r).map_or(r, |wa| sizing::clamp_into(r, wa));
            attrs = attrs.with_position(PhysicalPosition::new(r.x, r.y));
        }

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("Could not create a window: {e}");
                return;
            }
        };
        let surface = match softbuffer::Surface::new(context, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Could not create a drawing surface: {e}");
                return;
            }
        };

        let id = window.id();
        let mut frame = Frame::new(window, surface, bounds);
        frame.due = Some(Instant::now() + self.interval());
        // The placement's own image if it is still there; otherwise the next one after it.
        let wanted = placement.and_then(|p| p.image).map(|name| self.library.dir().join(name));
        let picture = match wanted.as_deref().and_then(|path| self.load_exact(path)) {
            Some(picture) => Some(picture),
            None => self.pick_picture(Some(id), wanted.as_deref().or(after.as_deref()), Step::NextUnshown),
        };
        frame.picture = picture;
        frame.message = self.no_images_message();
        frame.refit(&mut self.text);
        frame.window.set_visible(true);
        self.frames.insert(id, frame);
    }

    fn load_exact(&mut self, path: &Path) -> Option<Picture> {
        if self.failed.contains(path) || !path.is_file() {
            return None;
        }
        match Picture::load(path, self.max_image.0, self.max_image.1) {
            Ok(picture) => Some(picture),
            Err(e) => {
                eprintln!("Could not load {}: {e}", path.display());
                self.failed.insert(path.to_path_buf());
                None
            }
        }
    }

    fn no_images_message(&self) -> String {
        format!("No images found in {}", self.library.dir().display())
    }

    /// Chooses and decodes the image a frame moves to from `current`, skipping files
    /// that fail to decode. `None` if nothing in the library can be shown.
    fn pick_picture(&mut self, frame: Option<WindowId>, current: Option<&Path>, step: Step) -> Option<Picture> {
        let candidates: Vec<PathBuf> = match step {
            Step::Next => self.library.cycle_from(current).map(Path::to_path_buf).collect(),
            Step::Previous => self.library.cycle_back_from(current).map(Path::to_path_buf).collect(),
            Step::NextUnshown => {
                let shown: HashSet<&Path> = self
                    .frames
                    .iter()
                    .filter(|(id, _)| Some(**id) != frame)
                    .filter_map(|(_, f)| f.current_path())
                    .collect();
                let all: Vec<&Path> = self.library.cycle_from(current).collect();
                // Unshown images first; if every image is on screen, the plain next one.
                all.iter()
                    .filter(|p| !shown.contains(*p))
                    .chain(all.iter())
                    .map(|p| p.to_path_buf())
                    .collect()
            }
        };

        for path in candidates {
            if self.failed.contains(&path) {
                continue;
            }
            match Picture::load(&path, self.max_image.0, self.max_image.1) {
                Ok(picture) => return Some(picture),
                Err(e) => {
                    eprintln!("Could not load {}: {e}", path.display());
                    self.failed.insert(path);
                }
            }
        }
        None
    }

    /// Moves a frame to another image and restarts its countdown.
    fn step(&mut self, id: WindowId, step: Step) {
        let Some(current) = self.frames.get(&id).map(|f| f.current_path().map(Path::to_path_buf)) else {
            return;
        };
        let next = self.pick_picture(Some(id), current.as_deref(), step);
        let interval = self.interval();
        let Some(frame) = self.frames.get_mut(&id) else { return };
        if let Some(picture) = next {
            // The previous picture is dropped here, freeing its memory.
            frame.picture = Some(picture);
            frame.refit(&mut self.text);
        }
        if !frame.paused && !frame.ctrl_mode {
            frame.due = Some(Instant::now() + interval);
        }
    }

    fn toggle_paused(&mut self, id: WindowId) {
        let interval = self.interval();
        let Some(frame) = self.frames.get_mut(&id) else { return };
        frame.paused = !frame.paused;
        frame.due = (!frame.paused && !frame.ctrl_mode).then(|| Instant::now() + interval);
        frame.window.request_redraw();
    }

    fn close_frame(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        if let Some(frame) = self.frames.remove(&id) {
            self.settings.last_window = Some(frame.placement());
        }
        if self.frames.is_empty() {
            self.settings_file.save(&self.settings);
            event_loop.exit();
        }
    }

    fn new_frame_next_to(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        let Some(frame) = self.frames.get(&id) else { return };
        let mut placement = frame.placement();
        let offset = (NEW_WINDOW_OFFSET * frame.window.scale_factor()).round() as i32;
        placement.x += offset;
        placement.y += offset;
        placement.image = None;
        let after = frame.current_path().map(Path::to_path_buf);
        self.open_frame(event_loop, Some(placement), after);
    }

    fn start_watching(&mut self) {
        let proxy = self.proxy.clone();
        let filter = self.library.dir().to_path_buf();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res
                && event.paths.iter().any(|p| p.starts_with(&filter))
            {
                let _ = proxy.send_event(UserEvent::ImagesChanged);
            }
        });
        match watcher {
            Ok(mut w) => {
                // The parent catches the images folder itself being created or removed.
                if let Err(e) = w.watch(&self.home, RecursiveMode::NonRecursive) {
                    eprintln!("Could not watch {}: {e}", self.home.display());
                }
                self.watcher = Some(w);
                self.watch_images_folder();
            }
            Err(e) => eprintln!("Folder watching unavailable: {e}"),
        }
    }

    fn watch_images_folder(&mut self) {
        let Some(watcher) = self.watcher.as_mut() else { return };
        let dir = self.library.dir().to_path_buf();
        let exists = dir.is_dir();
        if exists && !self.watching_images {
            self.watching_images = watcher.watch(&dir, RecursiveMode::NonRecursive).is_ok();
        } else if !exists && self.watching_images {
            let _ = watcher.unwatch(&dir);
            self.watching_images = false;
        }
    }

    fn rescan(&mut self) {
        self.library.rescan();
        self.failed.clear();
        self.watch_images_folder();

        // Frames with nothing to show pick up newly available images. Frames whose image
        // was deleted keep showing it until they move on.
        let empty: Vec<WindowId> =
            self.frames.iter().filter(|(_, f)| f.picture.is_none()).map(|(id, _)| *id).collect();
        for id in empty {
            if let Some(picture) = self.pick_picture(Some(id), None, Step::NextUnshown)
                && let Some(frame) = self.frames.get_mut(&id)
            {
                frame.picture = Some(picture);
                frame.refit(&mut self.text);
            }
        }
        let message = self.no_images_message();
        for frame in self.frames.values_mut() {
            frame.message = message.clone();
            frame.window.request_redraw();
        }
    }

    fn largest_monitor(event_loop: &ActiveEventLoop) -> Option<(u32, u32)> {
        event_loop.available_monitors().map(|m| m.size()).fold(None, |acc, s| {
            let (w, h) = acc.unwrap_or((0, 0));
            Some((w.max(s.width), h.max(s.height)))
        })
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        match softbuffer::Context::new(event_loop.owned_display_handle()) {
            Ok(c) => self.context = Some(c),
            Err(e) => {
                eprintln!("Could not initialise drawing: {e}");
                event_loop.exit();
                return;
            }
        }
        if let Some(max) = Self::largest_monitor(event_loop) {
            self.max_image = max;
        }
        self.start_watching();
        let placement = self.settings.last_window.clone();
        self.open_frame(event_loop, placement, None);
        if self.frames.is_empty() {
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::ImagesChanged => self.rescan_at = Some(Instant::now() + RESCAN_DELAY),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !self.frames.contains_key(&id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close_frame(event_loop, id),
            WindowEvent::RedrawRequested => {
                if let Some(frame) = self.frames.get_mut(&id) {
                    frame.redraw(&mut self.text);
                }
            }
            WindowEvent::Resized(_) => {
                if let Some(frame) = self.frames.get(&id) {
                    frame.window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                // Moved to a monitor with different scaling: same logical size, new pixels.
                if let Some(frame) = self.frames.get_mut(&id) {
                    frame.refit(&mut self.text);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let ctrl = modifiers.state().control_key();
                let interval = self.interval();
                let Some(frame) = self.frames.get_mut(&id) else { return };
                if ctrl && !frame.ctrl_mode {
                    frame.enter_ctrl_mode();
                } else if !ctrl && frame.ctrl_mode {
                    end_ctrl_mode(frame, &mut self.text, interval);
                    self.settings.last_window = Some(frame.placement());
                    self.settings_file.save(&self.settings);
                }
            }
            WindowEvent::Focused(false) => {
                let interval = self.interval();
                if let Some(frame) = self.frames.get_mut(&id)
                    && frame.ctrl_mode
                {
                    end_ctrl_mode(frame, &mut self.text, interval);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let ctrl = self.frames.get(&id).is_some_and(|f| f.ctrl_mode);
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && ctrl
                    && event.physical_key == PhysicalKey::Code(KeyCode::KeyN)
                {
                    self.new_frame_next_to(event_loop, id);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(frame) = self.frames.get_mut(&id) {
                    frame.cursor = (position.x, position.y);
                    frame.update_cursor_icon();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => self.mouse_input(event_loop, id, state, button),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.rescan_at.is_some_and(|t| t <= now) {
            self.rescan_at = None;
            self.rescan();
        }
        let due: Vec<WindowId> =
            self.frames.iter().filter(|(_, f)| f.due.is_some_and(|t| t <= now)).map(|(id, _)| *id).collect();
        for id in due {
            self.step(id, Step::NextUnshown);
        }

        let next_wake = self.frames.values().filter_map(|f| f.due).chain(self.rescan_at).min();
        event_loop.set_control_flow(match next_wake {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }
}

impl App {
    fn mouse_input(&mut self, event_loop: &ActiveEventLoop, id: WindowId, state: ElementState, button: MouseButton) {
        let Some(frame) = self.frames.get(&id) else { return };
        let (x, y) = frame.cursor;
        let in_header = frame.in_header(&mut self.text, y);
        let ctrl_mode = frame.ctrl_mode;

        // The close button exists only in Ctrl mode.
        if frame.over_close_button(x, y) {
            if (button, state) == (MouseButton::Left, ElementState::Released) {
                self.close_frame(event_loop, id);
            }
            return;
        }

        if in_header && (button, state) == (MouseButton::Left, ElementState::Pressed) {
            let now = Instant::now();
            let Some(frame) = self.frames.get_mut(&id) else { return };
            let double = frame.last_header_press.is_some_and(|(t, (px, py))| {
                now.duration_since(t) <= platform::double_click_time() && (px - x).abs() <= 4.0 && (py - y).abs() <= 4.0
            });
            if double {
                self.close_frame(event_loop, id);
                return;
            }
            frame.last_header_press = Some((now, (x, y)));
        }

        // Ctrl mode: a left drag moves the window, or resizes it from an edge.
        if ctrl_mode {
            if (button, state) == (MouseButton::Left, ElementState::Pressed)
                && let Some(frame) = self.frames.get(&id)
            {
                let result = match frame.resize_edge() {
                    Some(edge) => frame.window.drag_resize_window(edge),
                    None => frame.window.drag_window(),
                };
                if let Err(e) = result {
                    eprintln!("Could not start moving or resizing: {e}");
                }
            }
            return;
        }

        if in_header || state != ElementState::Released {
            return;
        }
        match button {
            MouseButton::Left => self.step(id, Step::Next),
            MouseButton::Right => self.step(id, Step::Previous),
            MouseButton::Middle => self.toggle_paused(id),
            _ => {}
        }
    }
}

fn end_ctrl_mode(frame: &mut Frame, text: &mut TextEngine, interval: Duration) {
    frame.exit_ctrl_mode();
    frame.refit(text);
    if !frame.paused {
        frame.due = Some(Instant::now() + interval);
    }
}
