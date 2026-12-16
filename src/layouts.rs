//! Named layouts: one `layouts\<name>.toml` file per layout, next to the exe.

use crate::library::natural_cmp;
use crate::settings::WindowPlacement;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    #[serde(default, rename = "window")]
    pub windows: Vec<LayoutWindow>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LayoutWindow {
    #[serde(flatten)]
    pub placement: WindowPlacement,
    #[serde(default)]
    pub paused: bool,
    /// Depth in the stack of the layout's windows when saved: 1 = front. Absent in
    /// layouts saved before stacking was recorded; those load in no particular order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<u32>,
}

pub struct LayoutStore {
    dir: PathBuf,
}

impl LayoutStore {
    pub fn new(home: &Path) -> Self {
        Self { dir: home.join("layouts") }
    }

    /// Saved layout names, in natural order.
    pub fn names(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        names.sort_by(|a, b| natural_cmp(a, b));
        names
    }

    pub fn load(&self, name: &str) -> Result<Layout, String> {
        let path = self.path(name);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn save(&self, name: &str, layout: &Layout) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let text = toml::to_string_pretty(layout).map_err(|e| e.to_string())?;
        let path = self.path(name);
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Renames a layout. Refuses to replace a different layout already named `to`; a
    /// change of case only is allowed.
    pub fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        if !from.eq_ignore_ascii_case(to) && self.names().iter().any(|n| n.eq_ignore_ascii_case(to)) {
            return Err(format!("A layout named \u{201c}{to}\u{201d} already exists"));
        }
        let (src, dst) = (self.path(from), self.path(to));
        std::fs::rename(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        let path = self.path(name);
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.toml"))
    }
}

/// A layout name usable as a file name: trimmed, no characters Windows forbids in file
/// names, not a reserved device name. `None` if nothing usable is left.
pub fn clean_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim().to_string();
    const RESERVED: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "LPT1", "LPT2", "LPT3"];
    if cleaned.is_empty() || RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&cleaned)) {
        None
    } else {
        Some(cleaned)
    }
}

/// "Layout 1", "Layout 2", … — the first not already taken.
pub fn suggested_name(existing: &[String]) -> String {
    (1..)
        .map(|n| format!("Layout {n}"))
        .find(|candidate| !existing.iter().any(|e| e.eq_ignore_ascii_case(candidate)))
        .expect("unbounded range")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(image: &str, paused: bool) -> LayoutWindow {
        LayoutWindow {
            placement: WindowPlacement { x: 10, y: -20, box_width: 400.0, box_height: 300.0, folder: None, image: Some(image.into()) },
            paused,
            stack: None,
        }
    }

    #[test]
    fn round_trips() {
        let mut space = window("Saturn.png", true);
        space.placement.folder = Some("Space".into());
        let layout = Layout { windows: vec![space, window("Green Eye.jpg", false)] };
        let text = toml::to_string_pretty(&layout).unwrap();
        assert!(text.contains("[[window]]"), "{text}");
        assert_eq!(text.matches("folder = ").count(), 1, "the default folder is left out: {text}");
        assert_eq!(toml::from_str::<Layout>(&text).unwrap(), layout);
    }

    #[test]
    fn stacking_round_trips() {
        let mut front = window("Saturn.png", false);
        front.stack = Some(1);
        let mut back = window("Green Eye.jpg", false);
        back.stack = Some(2);
        let layout = Layout { windows: vec![back, front] };
        let text = toml::to_string_pretty(&layout).unwrap();
        assert!(text.contains("stack = 2"), "{text}");
        assert_eq!(toml::from_str::<Layout>(&text).unwrap(), layout);
    }

    #[test]
    fn layouts_without_stacking_still_load() {
        let text = "[[window]]
x = 10
y = -20
box_width = 400.0
box_height = 300.0
image = \"a.png\"
";
        let layout: Layout = toml::from_str(text).unwrap();
        assert_eq!(layout.windows, [window("a.png", false)]);
        assert!(!toml::to_string_pretty(&layout).unwrap().contains("stack"));
    }

    #[test]
    fn save_list_load_delete() {
        let dir = std::env::temp_dir().join(format!("my-images-layouts-test-{}", std::process::id()));
        let store = LayoutStore::new(&dir);
        assert!(store.names().is_empty());
        let layout = Layout { windows: vec![window("a.png", false)] };
        store.save("Desk 10", &layout).unwrap();
        store.save("Desk 9", &layout).unwrap();
        assert_eq!(store.names(), ["Desk 9", "Desk 10"]);
        assert_eq!(store.load("Desk 9").unwrap(), layout);
        store.delete("Desk 9").unwrap();
        assert_eq!(store.names(), ["Desk 10"]);
        store.save("Evening", &layout).unwrap();
        assert!(store.rename("Evening", "desk 10").is_err(), "must not overwrite another layout");
        store.rename("Evening", "Night").unwrap();
        store.rename("Night", "NIGHT").unwrap();
        assert_eq!(store.names(), ["Desk 10", "NIGHT"]);
        assert_eq!(store.load("NIGHT").unwrap(), layout);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Desk: left/right  "), Some("Desk leftright".into()));
        assert_eq!(clean_name("evening..."), Some("evening".into()));
        assert_eq!(clean_name("  "), None);
        assert_eq!(clean_name("con"), None);
    }

    #[test]
    fn suggestions_skip_taken_names() {
        assert_eq!(suggested_name(&[]), "Layout 1");
        assert_eq!(suggested_name(&["Layout 1".into(), "layout 2".into()]), "Layout 3");
    }
}
