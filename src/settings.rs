//! `settings.toml`, kept next to the exe.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_INTERVAL_SECS: u64 = 30;
pub const DEFAULT_BOX: f64 = 400.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub interval_secs: u64,
    /// Whether the image windows stay above other apps' windows.
    pub stay_on_top: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_window: Option<WindowPlacement>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { interval_secs: DEFAULT_INTERVAL_SECS, stay_on_top: true, startup_layout: None, last_window: None }
    }
}

/// Outer position in physical pixels; bounding box in logical pixels; the image folder
/// (a subfolder of `images\`; `None` means the default folder); the image shown, as a file
/// name inside that folder.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub box_width: f64,
    pub box_height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(home: &Path) -> Self {
        Self { path: home.join("settings.toml") }
    }

    /// A missing or unreadable file gives the defaults.
    pub fn load(&self) -> Settings {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return Settings::default();
        };
        match toml::from_str::<Settings>(&text) {
            Ok(mut s) => {
                s.interval_secs = s.interval_secs.max(1);
                s
            }
            Err(e) => {
                eprintln!("Ignoring unreadable {}: {e}", self.path.display());
                Settings::default()
            }
        }
    }

    pub fn save(&self, settings: &Settings) {
        let result = toml::to_string_pretty(settings)
            .map_err(|e| e.to_string())
            .and_then(|text| std::fs::write(&self.path, text).map_err(|e| e.to_string()));
        if let Err(e) = result {
            eprintln!("Could not save {}: {e}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let s = Settings {
            interval_secs: 60,
            stay_on_top: false,
            startup_layout: Some("Desk".into()),
            last_window: Some(WindowPlacement { x: -1200, y: 40, box_width: 520.0, box_height: 380.0, folder: Some("Space".into()), image: Some("Saturn.png".into()) }),
        };
        let text = toml::to_string_pretty(&s).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn partial_file_uses_defaults() {
        let s: Settings = toml::from_str("").unwrap();
        assert_eq!(s, Settings::default());
    }
}
