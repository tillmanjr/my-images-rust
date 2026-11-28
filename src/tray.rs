//! The tray icon and its menu: the app's home for app-wide actions.

use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::UI::Shell::{NIF_INFO, NIIF_WARNING, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};

/// Timer interval choices offered in the menu, in seconds.
pub const INTERVAL_PRESETS: &[(u64, &str)] = &[(10, "10 seconds"), (30, "30 seconds"), (60, "1 minute"), (300, "5 minutes")];

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    NewWindow,
    SaveLayout,
    LoadLayout(String),
    ToggleStartup(String),
    DeleteLayout(String),
    SetInterval(u64),
    BringToFront,
    Quit,
}

/// What the menu shows; the menu is rebuilt whenever this changes.
pub struct MenuState<'a> {
    pub layouts: &'a [String],
    pub startup_layout: Option<&'a str>,
    pub interval_secs: u64,
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, Action>,
}

impl Tray {
    pub fn new(state: &MenuState) -> Result<Self, String> {
        let (menu, actions) = build_menu(state);
        let icon = TrayIconBuilder::new()
            .with_tooltip("My Images")
            .with_icon(app_icon())
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { icon, actions })
    }

    pub fn rebuild(&mut self, state: &MenuState) {
        let (menu, actions) = build_menu(state);
        self.icon.set_menu(Some(Box::new(menu)));
        self.actions = actions;
    }

    pub fn action(&self, id: &MenuId) -> Option<Action> {
        self.actions.get(id).cloned()
    }

    /// Shows a balloon notification from the tray icon.
    pub fn notify(&self, title: &str, message: &str) {
        // SAFETY: NOTIFYICONDATAW is plain data; the HWND belongs to the live tray icon.
        unsafe {
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = self.icon.window_handle();
            data.uFlags = NIF_INFO;
            data.dwInfoFlags = NIIF_WARNING;
            copy_wide(&mut data.szInfoTitle, title);
            copy_wide(&mut data.szInfo, message);
            // tray-icon doesn't expose the icon's numeric id, only its window. The window
            // belongs to this one icon, so try the first few ids: only the real one matches.
            let shown = (1..=8).any(|id| {
                data.uID = id;
                Shell_NotifyIconW(NIM_MODIFY, &data) != 0
            });
            if !shown {
                eprintln!("Could not show notification: {title}: {message}");
            }
        }
    }
}

fn copy_wide(dst: &mut [u16], text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(dst.len() - 1).collect();
    dst[..wide.len()].copy_from_slice(&wide);
    dst[wide.len()] = 0;
}

/// Creates a menu item and records which action it triggers.
fn item(actions: &mut HashMap<MenuId, Action>, text: &str, action: Action) -> MenuItem {
    let item = MenuItem::new(text, true, None);
    actions.insert(item.id().clone(), action);
    item
}

fn check(actions: &mut HashMap<MenuId, Action>, text: &str, checked: bool, action: Action) -> CheckMenuItem {
    let item = CheckMenuItem::new(text, true, checked, None);
    actions.insert(item.id().clone(), action);
    item
}

fn build_menu(state: &MenuState) -> (Menu, HashMap<MenuId, Action>) {
    let mut actions = HashMap::new();
    let a = &mut actions;

    let layouts = Submenu::new("Layouts", true);
    if state.layouts.is_empty() {
        let _ = layouts.append(&MenuItem::new("(none saved)", false, None));
    }
    for name in state.layouts {
        let is_startup = state.startup_layout == Some(name.as_str());
        let label = if is_startup { format!("{name}  (startup)") } else { name.clone() };
        let sub = Submenu::new(label, true);
        let _ = sub.append(&item(a, "Load", Action::LoadLayout(name.clone())));
        let _ = sub.append(&check(a, "Load at startup", is_startup, Action::ToggleStartup(name.clone())));
        let _ = sub.append(&PredefinedMenuItem::separator());
        let _ = sub.append(&item(a, "Delete…", Action::DeleteLayout(name.clone())));
        let _ = layouts.append(&sub);
    }

    let interval = Submenu::new("Interval", true);
    for &(secs, label) in INTERVAL_PRESETS {
        let _ = interval.append(&check(a, label, secs == state.interval_secs, Action::SetInterval(secs)));
    }

    let menu = Menu::new();
    let _ = menu.append(&item(a, "New window", Action::NewWindow));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&item(a, "Save layout…", Action::SaveLayout));
    let _ = menu.append(&layouts);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&interval);
    let _ = menu.append(&item(a, "Bring all windows to front", Action::BringToFront));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&item(a, "Quit", Action::Quit));
    (menu, actions)
}

/// A small picture-frame icon: an AntiqueWhite frame around a dark landscape with a hill
/// and a sun, drawn at 32x32.
fn app_icon() -> Icon {
    const N: u32 = 32;
    let frame = [250u8, 235, 215, 255];
    let inside = [32u8, 32, 32, 255];
    let hill = [128u8, 150, 120, 255];
    let sun = [235u8, 200, 120, 255];
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let border = x < 3 || y < 5 || x >= N - 3 || y >= N - 5;
            let (fx, fy) = (f64::from(x), f64::from(y));
            let in_sun = (fx - 21.0).powi(2) + (fy - 11.5).powi(2) <= 9.0;
            let in_hill = fy >= 18.0 + ((fx - 11.0) / 7.0).powi(2) * 3.0;
            let px = if border {
                frame
            } else if in_sun {
                sun
            } else if in_hill {
                hill
            } else {
                inside
            };
            rgba.extend_from_slice(&px);
        }
    }
    Icon::from_rgba(rgba, N, N).expect("icon dimensions match the buffer")
}
