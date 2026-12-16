//! The application: owns the image library, the frames, and the event loop handlers.

use crate::about;
use crate::decoder::{Decoded, Decoder};
use crate::frame::{Frame, Pending};
use crate::header::TextEngine;
use crate::layouts::{Layout, LayoutStore, LayoutWindow, suggested_name};
use crate::stacking::{self, Slot};
use crate::library::{DEFAULT_FOLDER, Libraries, Library, same_folder};
use crate::platform;
use crate::prompt::{Prompt, PromptKind, PromptResult};
use crate::settings::{DEFAULT_BOX, Settings, SettingsFile, WindowPlacement};
use crate::sizing::{self, Rect, Size};
use crate::tray::{Action, MenuState, Notice, Tray};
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

pub enum UserEvent {
    ImagesChanged,
    /// A background decode finished.
    Decoded(Decoded<WindowId>),
    Menu(tray_icon::menu::MenuId),
    /// Another launch for the same folder asked this copy to come forward.
    Activate,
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
    libraries: Libraries,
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
    decoder: Decoder<WindowId>,
    layouts: LayoutStore,
    tray: Option<Tray>,
    prompt: Option<Prompt>,
    /// The layout last loaded or saved; the tray's "Save" updates it in place.
    current_layout: Option<String>,
    /// The image window most recently focused; where "New window" opens next to.
    last_focused: Option<WindowId>,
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
        let libraries = Libraries::new(home.join("images"));
        let layouts = LayoutStore::new(&home);
        let decoder_proxy = std::sync::Mutex::new(proxy.clone());
        let decoder = Decoder::new(move |decoded| {
            let _ = decoder_proxy.lock().expect("proxy lock").send_event(UserEvent::Decoded(decoded));
        });
        Self {
            home,
            settings_file,
            settings,
            libraries,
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
            decoder,
            layouts,
            tray: None,
            prompt: None,
            current_layout: None,
            last_focused: None,
        }
    }

    fn interval(&self) -> Duration {
        Duration::from_secs(self.settings.interval_secs.max(1))
    }

    /// Opens an image window. Returns the placement's image name if that image was
    /// missing (the window then shows the next one instead). `stack` is its depth in a
    /// layout being loaded.
    fn open_frame(
        &mut self,
        event_loop: &ActiveEventLoop,
        placement: Option<WindowPlacement>,
        after: Option<PathBuf>,
        paused: bool,
        stack: Option<u32>,
    ) -> Option<String> {
        let Some(context) = &self.context else { return None };
        let bounds = placement
            .as_ref()
            .map(|p| Size { w: p.box_width, h: p.box_height })
            .unwrap_or(Size { w: DEFAULT_BOX, h: DEFAULT_BOX });

        let mut attrs = winit::window::Window::default_attributes()
            .with_title("My Images")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(self.window_level())
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(bounds.w, bounds.h));
        // The saved top-left, kept exactly while it is on a monitor; one no longer
        // connected moves onto the nearest monitor.
        let home = placement.as_ref().map(|p| {
            let corner = Rect { x: p.x, y: p.y, w: 1, h: 1 };
            let corner = platform::work_area_near(corner).map_or(corner, |wa| sizing::clamp_into(corner, wa));
            PhysicalPosition::new(corner.x, corner.y)
        });
        if let Some(home) = home {
            attrs = attrs.with_position(home);
        }

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("Could not create a window: {e}");
                return None;
            }
        };
        let surface = match softbuffer::Surface::new(context, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Could not create a drawing surface: {e}");
                return None;
            }
        };

        let id = window.id();
        let folder = placement.as_ref().and_then(|p| p.folder.clone()).unwrap_or_else(|| DEFAULT_FOLDER.to_string());
        let library = self.libraries.get(&folder);
        let message = no_images_message(library.dir());
        let title_rules = library.title_rules();
        // The placement's own image if it is still there; otherwise the next one after it.
        // The window stays hidden until its image has been decoded.
        let wanted_name = placement.and_then(|p| p.image);
        let wanted = wanted_name.as_ref().map(|name| library.dir().join(name));
        let found = wanted.clone().filter(|path| library.contains(path));
        let missing = match (&wanted_name, &found) {
            (Some(name), None) if same_folder(&folder, DEFAULT_FOLDER) => Some(name.clone()),
            (Some(name), None) => Some(format!("{folder}\\{name}")),
            _ => None,
        };

        let mut frame = Frame::new(window, surface, bounds, folder, home);
        frame.paused = paused;
        frame.stack = stack;
        frame.due = (!paused).then(|| Instant::now() + self.interval());
        frame.message = message;
        frame.title_rules = title_rules;
        self.frames.insert(id, frame);
        self.request_picture(id, wanted.as_deref().or(after.as_deref()), Step::NextUnshown, found);
        missing
    }

    /// The images a frame could move to from `current`, best first, from the frame's own
    /// folder. Files that failed to decode are left out.
    fn candidates(&self, frame: WindowId, current: Option<&Path>, step: Step) -> Vec<PathBuf> {
        let Some(library) = self.frames.get(&frame).and_then(|f| self.libraries.peek(&f.folder)) else {
            return Vec::new();
        };
        let candidates: Vec<PathBuf> = match step {
            Step::Next => library.cycle_from(current).map(Path::to_path_buf).collect(),
            Step::Previous => library.cycle_back_from(current).map(Path::to_path_buf).collect(),
            Step::NextUnshown => {
                // Other windows' images, counting ones still being decoded.
                let shown: HashSet<&Path> =
                    self.frames.iter().filter(|(id, _)| **id != frame).filter_map(|(_, f)| f.heading_to()).collect();
                let all: Vec<&Path> = library.cycle_from(current).collect();
                // Unshown images first; if every image is on screen, the plain next one.
                all.iter()
                    .filter(|p| !shown.contains(*p))
                    .chain(all.iter())
                    .map(|p| p.to_path_buf())
                    .collect()
            }
        };

        let mut seen = HashSet::new();
        candidates.into_iter().filter(|p| !self.failed.contains(p) && seen.insert(p.clone())).collect()
    }

    /// Starts decoding the image a frame moves to, in the background. The frame keeps
    /// showing its current image until the new one is ready (see `picture_ready`).
    /// `first`, if given, is tried before the usual candidates.
    fn request_picture(&mut self, id: WindowId, current: Option<&Path>, step: Step, first: Option<PathBuf>) {
        let mut candidates = self.candidates(id, current, step);
        if let Some(first) = first {
            candidates.retain(|p| *p != first);
            candidates.insert(0, first);
        }
        if candidates.is_empty() {
            // Nothing to decode: show the window as it is (e.g. "No images found").
            if let Some(frame) = self.frames.get_mut(&id) {
                frame.pending = None;
                frame.refit(&mut self.text);
                frame.show();
            }
            return;
        }
        let target = candidates.first().cloned();
        self.decoder.request(id, candidates, self.max_image);
        if let Some(frame) = self.frames.get_mut(&id) {
            frame.pending = Some(Pending { target });
        }
    }

    /// A background decode finished: show the new image.
    fn picture_ready(&mut self, decoded: Decoded<WindowId>) {
        if !self.decoder.is_current(decoded.key, decoded.generation) {
            return;
        }
        self.failed.extend(decoded.failed);
        let Some(frame) = self.frames.get_mut(&decoded.key) else { return };
        frame.pending = None;
        if let Some(picture) = decoded.picture {
            // The previous picture is dropped here, freeing its memory.
            frame.picture = Some(picture);
        }
        frame.refit(&mut self.text);
        let first_showing = !frame.is_visible();
        frame.show();
        if first_showing {
            self.slot_in(decoded.key);
        }
        self.remember(decoded.key);
    }

    /// A layout's window has just appeared: put it at its saved depth among the layout's
    /// windows already showing.
    fn slot_in(&self, id: WindowId) {
        let Some(frame) = self.frames.get(&id) else { return };
        let Some(stack) = frame.stack else { return };
        let shown = self
            .frames
            .iter()
            .filter(|&(other, f)| *other != id && f.is_visible())
            .filter_map(|(other, f)| f.stack.map(|depth| (*other, depth)));
        let above = match stacking::slot(stack, shown) {
            Slot::Top => None,
            Slot::Below(other) => self.frames.get(&other).map(|f| f.window.as_ref()),
        };
        platform::place_below(&frame.window, above);
    }

    /// The frames from front to back.
    fn frames_front_to_back(&self) -> Vec<WindowId> {
        let ids: Vec<WindowId> = self.frames.keys().copied().collect();
        let windows: Vec<&winit::window::Window> = ids.iter().map(|id| self.frames[id].window.as_ref()).collect();
        let mut order: Vec<WindowId> = platform::front_to_back(&windows).into_iter().map(|i| ids[i]).collect();
        // Any window Windows did not report goes at the back rather than being lost.
        let unlisted: Vec<WindowId> = ids.iter().filter(|id| !order.contains(id)).copied().collect();
        order.extend(unlisted);
        order
    }

    /// Moves a frame to another image and restarts its countdown.
    fn step(&mut self, id: WindowId, step: Step) {
        // Rapid clicks step on from the image already on its way, not the one on screen.
        let Some(current) = self.frames.get(&id).map(|f| f.heading_to().map(Path::to_path_buf)) else {
            return;
        };
        self.step_from(id, current.as_deref(), step);
    }

    fn step_from(&mut self, id: WindowId, current: Option<&Path>, step: Step) {
        self.request_picture(id, current, step, None);
        let interval = self.interval();
        if let Some(frame) = self.frames.get_mut(&id)
            && !frame.paused
            && !frame.ctrl_mode
        {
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
        self.decoder.cancel(id);
        if let Some(frame) = self.frames.remove(&id) {
            self.settings.last_window = Some(frame.placement());
        }
        if self.frames.is_empty() {
            self.quit(event_loop);
        }
    }

    /// The window whose placement is remembered as the last-used one: the most recently
    /// focused, or the only window if none has been focused.
    fn remembered_frame(&self) -> Option<WindowId> {
        let focused = self.last_focused.filter(|id| self.frames.contains_key(id));
        focused.or_else(|| (self.frames.len() == 1).then(|| *self.frames.keys().next().expect("one frame")))
    }

    /// Saves the remembered window's placement whenever it changes, so nothing is lost if
    /// Windows shuts down with the app still running.
    fn remember(&mut self, id: WindowId) {
        if self.remembered_frame() != Some(id) {
            return;
        }
        let Some(placement) = self.frames.get(&id).map(Frame::placement) else { return };
        if self.settings.last_window.as_ref() != Some(&placement) {
            self.settings.last_window = Some(placement);
            self.settings_file.save(&self.settings);
        }
    }

    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        let remembered = self.remembered_frame().or_else(|| self.frames.keys().next().copied());
        if let Some(frame) = remembered.and_then(|id| self.frames.get(&id)) {
            self.settings.last_window = Some(frame.placement());
        }
        self.settings_file.save(&self.settings);
        self.prompt = None;
        self.frames.clear();
        event_loop.exit();
    }

    fn new_frame_next_to(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        let Some(frame) = self.frames.get(&id) else { return };
        let mut placement = frame.placement();
        let offset = (NEW_WINDOW_OFFSET * frame.window.scale_factor()).round() as i32;
        placement.x += offset;
        placement.y += offset;
        placement.image = None;
        let after = frame.current_path().map(Path::to_path_buf);
        self.open_frame(event_loop, Some(placement), after, false, None);
    }

    fn start_watching(&mut self) {
        let proxy = self.proxy.clone();
        let filter = self.libraries.root().to_path_buf();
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

    /// Watches `images\` and all its image folders, while it exists.
    fn watch_images_folder(&mut self) {
        let Some(watcher) = self.watcher.as_mut() else { return };
        let dir = self.libraries.root().to_path_buf();
        let exists = dir.is_dir();
        if exists && !self.watching_images {
            self.watching_images = watcher.watch(&dir, RecursiveMode::Recursive).is_ok();
        } else if !exists && self.watching_images {
            let _ = watcher.unwatch(&dir);
            self.watching_images = false;
        }
    }

    fn rescan(&mut self) {
        self.libraries.rescan(self.frames.values().map(|f| f.folder.as_str()));
        self.failed.clear();
        self.watch_images_folder();

        // Frames with nothing to show pick up newly available images. Frames whose image
        // was deleted keep showing it until they move on.
        let empty: Vec<WindowId> = self
            .frames
            .iter()
            .filter(|(_, f)| f.picture.is_none() && f.pending.is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in empty {
            self.request_picture(id, None, Step::NextUnshown, None);
        }
        for frame in self.frames.values_mut() {
            frame.message = no_images_message(&self.libraries.root().join(&frame.folder));
            let title_rules = self.libraries.peek(&frame.folder).and_then(Library::title_rules);
            if title_rules != frame.title_rules {
                // A changed `titles.toml` can change the header's height.
                frame.title_rules = title_rules;
                frame.refit(&mut self.text);
            }
            frame.window.request_redraw();
        }
    }

    /// Ctrl+right-click: a menu of the image folders; picking one switches the window to it.
    fn choose_folder(&mut self, id: WindowId) {
        let Some(frame) = self.frames.get(&id) else { return };
        let mut folders = self.libraries.folder_names();
        if !folders.iter().any(|f| same_folder(f, &frame.folder)) {
            folders.push(frame.folder.clone());
        }
        let root = self.libraries.root();
        let labels: Vec<String> = folders
            .iter()
            .map(|f| if root.join(f).is_dir() { f.clone() } else { format!("{f}  (missing)") })
            .collect();
        let mut entries = vec![platform::MenuEntry::Heading("Image folder"), platform::MenuEntry::Separator];
        entries.extend(labels.iter().zip(&folders).map(|(label, f)| platform::MenuEntry::Choice {
            label,
            checked: same_folder(f, &frame.folder),
        }));
        // The heading and separator come before the folders.
        let Some(picked) = platform::popup_menu(&frame.window, &entries).and_then(|i| i.checked_sub(2)) else {
            return;
        };
        let folder = folders[picked].clone();
        if same_folder(&folder, &frame.folder) {
            return;
        }
        let library = self.libraries.get(&folder);
        let (message, empty) = (no_images_message(library.dir()), library.cycle_from(None).next().is_none());
        let title_rules = library.title_rules();
        let Some(frame) = self.frames.get_mut(&id) else { return };
        frame.folder = folder;
        frame.message = message;
        frame.title_rules = title_rules;
        if empty {
            // Nothing to show from the new folder: show its "No images found" message.
            frame.picture = None;
        }
        // Start the new folder from its first image not already on screen.
        self.step_from(id, None, Step::NextUnshown);
        self.remember(id);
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
        self.start_tray();
        self.start_watching();

        let startup = self.settings.startup_layout.clone();
        let loaded = startup.is_some_and(|name| self.load_layout(event_loop, &name));
        if !loaded {
            let placement = self.settings.last_window.clone();
            self.open_frame(event_loop, placement, None, false, None);
        }
        if self.frames.is_empty() {
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::ImagesChanged => self.rescan_at = Some(Instant::now() + RESCAN_DELAY),
            UserEvent::Decoded(decoded) => self.picture_ready(decoded),
            UserEvent::Activate => self.menu_action(event_loop, Action::BringToFront),
            UserEvent::Menu(id) => {
                if let Some(action) = self.tray.as_ref().and_then(|t| t.action(&id)) {
                    self.menu_action(event_loop, action);
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.prompt.as_ref().is_some_and(|p| p.window.id() == id) {
            self.prompt_event(event);
            return;
        }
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
                    self.remember(id);
                }
            }
            WindowEvent::Focused(true) => {
                self.last_focused = Some(id);
                self.remember(id);
            }
            WindowEvent::Focused(false) => {
                let interval = self.interval();
                if let Some(frame) = self.frames.get_mut(&id)
                    && frame.ctrl_mode
                {
                    end_ctrl_mode(frame, &mut self.text, interval);
                }
            }
            // Synthetic events replay keys already held when a window gains focus; only
            // real presses count.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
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

        // Ctrl mode: a left drag moves the window, or resizes it from an edge; a right
        // click chooses the image folder.
        if ctrl_mode {
            if (button, state) == (MouseButton::Right, ElementState::Released) {
                self.choose_folder(id);
                return;
            }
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

fn no_images_message(dir: &Path) -> String {
    format!("No images found in {}", dir.display())
}

fn end_ctrl_mode(frame: &mut Frame, text: &mut TextEngine, interval: Duration) {
    frame.exit_ctrl_mode();
    frame.refit(text);
    if !frame.paused {
        frame.due = Some(Instant::now() + interval);
    }
}

// Tray, layouts and the save prompt.
impl App {
    fn window_level(&self) -> WindowLevel {
        if self.settings.stay_on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }
    }

    fn menu_state(&self) -> MenuState {
        MenuState {
            layouts: self.layouts.names(),
            startup_layout: self.settings.startup_layout.clone(),
            current_layout: self.current_layout.clone(),
            interval_secs: self.settings.interval_secs,
            stay_on_top: self.settings.stay_on_top,
        }
    }

    fn start_tray(&mut self) {
        let proxy = self.proxy.clone();
        tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: tray_icon::menu::MenuEvent| {
            let _ = proxy.send_event(UserEvent::Menu(event.id));
        })));
        match Tray::new(&self.menu_state()) {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => eprintln!("Could not create the tray icon: {e}"),
        }
    }

    fn rebuild_tray_menu(&mut self) {
        let state = self.menu_state();
        if let Some(tray) = self.tray.as_mut() {
            tray.rebuild(&state);
        }
    }

    fn notify(&self, title: &str, message: &str) {
        self.notify_as(Notice::Warning, title, message);
    }

    fn notify_as(&self, notice: Notice, title: &str, message: &str) {
        match &self.tray {
            Some(tray) => tray.notify(notice, title, message),
            None => eprintln!("{title}: {message}"),
        }
    }

    fn menu_action(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::NewWindow => {
                let anchor = self.last_focused.filter(|id| self.frames.contains_key(id));
                match anchor.or_else(|| self.frames.keys().next().copied()) {
                    Some(id) => self.new_frame_next_to(event_loop, id),
                    None => {
                        let placement = self.settings.last_window.clone().map(|p| WindowPlacement { image: None, ..p });
                        self.open_frame(event_loop, placement, None, false, None);
                    }
                }
            }
            Action::SaveCurrent(name) => self.save_layout(&name),
            Action::SaveLayout => self.open_prompt(event_loop, PromptKind::Save),
            Action::RenameLayout(name) => self.open_prompt(event_loop, PromptKind::Rename { from: name }),
            Action::LoadLayout(name) => {
                self.load_layout(event_loop, &name);
            }
            Action::ToggleStartup(name) => {
                let is_startup = self.settings.startup_layout.as_deref() == Some(name.as_str());
                self.settings.startup_layout = if is_startup { None } else { Some(name) };
                self.settings_file.save(&self.settings);
                self.rebuild_tray_menu();
            }
            Action::DeleteLayout(name) => {
                if platform::confirm("Delete layout", &format!("Delete the layout \u{201c}{name}\u{201d}?")) {
                    if let Err(e) = self.layouts.delete(&name) {
                        self.notify("Could not delete the layout", &e);
                    }
                    if self.current_layout.as_deref() == Some(name.as_str()) {
                        self.current_layout = None;
                    }
                    if self.settings.startup_layout.as_deref() == Some(name.as_str()) {
                        self.settings.startup_layout = None;
                        self.settings_file.save(&self.settings);
                    }
                }
                self.rebuild_tray_menu();
            }
            Action::SetInterval(secs) => {
                self.settings.interval_secs = secs;
                self.settings_file.save(&self.settings);
                let next = Instant::now() + self.interval();
                for frame in self.frames.values_mut().filter(|f| f.due.is_some()) {
                    frame.due = Some(next);
                }
                self.rebuild_tray_menu();
            }
            Action::ToggleStayOnTop => {
                self.settings.stay_on_top = !self.settings.stay_on_top;
                self.settings_file.save(&self.settings);
                let level = self.window_level();
                for frame in self.frames.values() {
                    frame.window.set_window_level(level);
                }
                self.rebuild_tray_menu();
            }
            Action::BringToFront => {
                // Raising and focusing reorder the windows; put them back as they were.
                let order = self.frames_front_to_back();
                for frame in self.frames.values_mut() {
                    // Passing through the other level and back raises the window: above
                    // other always-on-top windows, or (when not staying on top) to the top
                    // of the normal windows. Refitting pulls it back inside its work area.
                    let (other, level) = match self.settings.stay_on_top {
                        true => (WindowLevel::Normal, WindowLevel::AlwaysOnTop),
                        false => (WindowLevel::AlwaysOnTop, WindowLevel::Normal),
                    };
                    frame.window.set_window_level(other);
                    frame.window.set_window_level(level);
                    frame.refit(&mut self.text);
                }
                let target = self.remembered_frame().or_else(|| self.frames.keys().next().copied());
                if let Some(frame) = target.and_then(|id| self.frames.get(&id)) {
                    frame.window.focus_window();
                }
                let windows: Vec<&winit::window::Window> =
                    order.iter().filter_map(|id| self.frames.get(id)).map(|f| f.window.as_ref()).collect();
                platform::restack(&windows);
            }
            Action::About => {
                let built = about::built_unix().and_then(platform::local_time);
                platform::inform("About My Images", &about::about_text(env!("CARGO_PKG_VERSION"), built, &self.home));
            }
            Action::Quit => self.quit(event_loop),
        }
    }

    /// Replaces the open windows with a saved layout. Returns whether it loaded.
    fn load_layout(&mut self, event_loop: &ActiveEventLoop, name: &str) -> bool {
        let layout = match self.layouts.load(name) {
            Ok(layout) if !layout.windows.is_empty() => layout,
            Ok(_) => {
                self.notify("Layout is empty", &format!("\u{201c}{name}\u{201d} has no windows."));
                return false;
            }
            Err(e) => {
                self.notify("Could not load the layout", &e);
                return false;
            }
        };

        // Close the current windows first, so the layout's images are not skipped as
        // duplicates of what is on screen now.
        for id in self.frames.keys() {
            self.decoder.cancel(*id);
        }
        self.frames.clear();
        self.last_focused = None;
        let missing: Vec<String> = layout
            .windows
            .into_iter()
            .filter_map(|w| self.open_frame(event_loop, Some(w.placement), None, w.paused, w.stack))
            .collect();
        if !missing.is_empty() {
            self.notify(&format!("Missing images in \u{201c}{name}\u{201d}"), &missing.join(", "));
        }
        self.current_layout = Some(name.to_string());
        self.rebuild_tray_menu();
        true
    }

    fn open_prompt(&mut self, event_loop: &ActiveEventLoop, kind: PromptKind) {
        if let Some(prompt) = &self.prompt {
            prompt.window.focus_window();
            return;
        }
        let Some(context) = &self.context else { return };
        let existing = self.layouts.names();
        let suggestion = match &kind {
            // "Save layout as…" starts from the current layout's name, if there is one.
            PromptKind::Save => self.current_layout.clone().unwrap_or_else(|| suggested_name(&existing)),
            PromptKind::Rename { from } => from.clone(),
        };
        match Prompt::open(event_loop, context, kind, suggestion, existing) {
            Ok(prompt) => self.prompt = Some(prompt),
            Err(e) => eprintln!("Could not open the save window: {e}"),
        }
    }

    fn prompt_event(&mut self, event: WindowEvent) {
        let Some(prompt) = self.prompt.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => self.prompt = None,
            WindowEvent::RedrawRequested => prompt.redraw(&mut self.text),
            WindowEvent::ModifiersChanged(modifiers) => prompt.set_modifiers(modifiers.state()),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => match prompt.key(&event) {
                PromptResult::Pending => {}
                PromptResult::Cancel => self.prompt = None,
                PromptResult::Submit(name) => {
                    let kind = self.prompt.take().map(|p| p.kind);
                    match kind {
                        Some(PromptKind::Save) => self.save_layout(&name),
                        Some(PromptKind::Rename { from }) => self.rename_layout(&from, &name),
                        None => {}
                    }
                }
            },
            _ => {}
        }
    }

    fn rename_layout(&mut self, from: &str, to: &str) {
        if let Err(e) = self.layouts.rename(from, to) {
            self.notify("Could not rename the layout", &e);
            return;
        }
        if self.settings.startup_layout.as_deref() == Some(from) {
            self.settings.startup_layout = Some(to.to_string());
            self.settings_file.save(&self.settings);
        }
        if self.current_layout.as_deref() == Some(from) {
            self.current_layout = Some(to.to_string());
        }
        self.rebuild_tray_menu();
        self.notify_as(Notice::Info, "Layout renamed", &format!("\u{201c}{from}\u{201d} is now \u{201c}{to}\u{201d}"));
    }

    fn save_layout(&mut self, name: &str) {
        let mut windows: Vec<LayoutWindow> = (1..)
            .zip(self.frames_front_to_back())
            .map(|(depth, id)| {
                let f = &self.frames[&id];
                LayoutWindow { placement: f.placement(), paused: f.paused, stack: Some(depth) }
            })
            .collect();
        // Top-to-bottom, left-to-right, so the file reads in screen order.
        windows.sort_by_key(|w| (w.placement.y, w.placement.x));
        match self.layouts.save(name, &Layout { windows }) {
            Ok(()) => {
                self.current_layout = Some(name.to_string());
                self.rebuild_tray_menu();
                self.notify_as(Notice::Info, "Layout saved", &format!("\u{201c}{name}\u{201d}"));
            }
            Err(e) => self.notify("Could not save the layout", &e),
        }
    }
}
