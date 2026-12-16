//! The tray icon and its menu: the app's home for app-wide actions.

use crate::icon_art;
use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::UI::Shell::{
    NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIIF_WARNING, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};

/// Timer interval choices offered in the menu, in seconds.
pub const INTERVAL_PRESETS: &[(u64, &str)] = &[(10, "10 seconds"), (30, "30 seconds"), (60, "1 minute"), (300, "5 minutes")];

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    NewWindow,
    /// Overwrite the current layout (the one last loaded or saved) without asking.
    SaveCurrent(String),
    /// Ask for a name, then save.
    SaveLayout,
    LoadLayout(String),
    RenameLayout(String),
    ToggleStartup(String),
    DeleteLayout(String),
    SetInterval(u64),
    ToggleStayOnTop,
    BringToFront,
    About,
    Quit,
}

/// What the menu shows; the menu is rebuilt whenever this changes.
pub struct MenuState {
    pub layouts: Vec<String>,
    pub startup_layout: Option<String>,
    /// The layout last loaded or saved, which "Save" updates.
    pub current_layout: Option<String>,
    pub interval_secs: u64,
    pub stay_on_top: bool,
}

/// How a balloon notification is presented.
#[derive(Clone, Copy)]
pub enum Notice {
    /// A quiet confirmation.
    Info,
    /// Something went wrong or is missing.
    Warning,
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, Action>,
}

impl Tray {
    pub fn new(state: &MenuState) -> Result<Self, String> {
        let (menu, actions) = build_menu(state);
        let icon = TrayIconBuilder::new()
            .with_tooltip(concat!("My Images ", env!("CARGO_PKG_VERSION")))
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
    pub fn notify(&self, notice: Notice, title: &str, message: &str) {
        // SAFETY: NOTIFYICONDATAW is plain data; the HWND belongs to the live tray icon.
        unsafe {
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = self.icon.window_handle();
            data.uFlags = NIF_INFO;
            data.dwInfoFlags = match notice {
                Notice::Info => NIIF_INFO | NIIF_NOSOUND,
                Notice::Warning => NIIF_WARNING,
            };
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
    for name in &state.layouts {
        let is_startup = state.startup_layout.as_deref() == Some(name.as_str());
        let label = if is_startup { format!("{name}  (startup)") } else { name.clone() };
        let sub = Submenu::new(label, true);
        let _ = sub.append(&item(a, "Load", Action::LoadLayout(name.clone())));
        let _ = sub.append(&item(a, "Rename…", Action::RenameLayout(name.clone())));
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
    match &state.current_layout {
        Some(current) => {
            let label = format!("Save \u{201c}{current}\u{201d}");
            let _ = menu.append(&item(a, &label, Action::SaveCurrent(current.clone())));
            let _ = menu.append(&item(a, "Save layout as…", Action::SaveLayout));
        }
        None => {
            let _ = menu.append(&item(a, "Save layout…", Action::SaveLayout));
        }
    }
    let _ = menu.append(&layouts);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&interval);
    let _ = menu.append(&check(a, "Stay on top", state.stay_on_top, Action::ToggleStayOnTop));
    let _ = menu.append(&item(a, "Bring all windows to front", Action::BringToFront));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&item(a, "About My Images", Action::About));
    let _ = menu.append(&item(a, "Quit", Action::Quit));
    (menu, actions)
}

fn app_icon() -> Icon {
    const SIZE: u32 = 32;
    Icon::from_rgba(icon_art::rgba(SIZE), SIZE, SIZE).expect("icon dimensions match the buffer")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tray_icon::menu::MenuItemKind;

    fn label(kind: &MenuItemKind) -> String {
        match kind {
            MenuItemKind::MenuItem(i) => i.text(),
            MenuItemKind::Check(i) => i.text(),
            MenuItemKind::Submenu(i) => i.text(),
            MenuItemKind::Predefined(_) => "—".into(),
            _ => "?".into(),
        }
    }

    #[test]
    fn about_sits_above_quit() {
        let state = MenuState {
            layouts: Vec::new(),
            startup_layout: None,
            current_layout: None,
            interval_secs: 30,
            stay_on_top: true,
        };
        let (menu, actions) = build_menu(&state);
        let labels: Vec<String> = menu.items().iter().map(label).collect();
        assert_eq!(labels[labels.len() - 4..], ["Bring all windows to front", "—", "About My Images", "Quit"], "{labels:?}");
        assert!(actions.values().any(|a| matches!(a, Action::About)));
    }
}
