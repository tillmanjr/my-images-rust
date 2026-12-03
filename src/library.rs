//! The sorted lists of image files in the image folders: `images\default\` and its
//! sibling subfolders of `images\`, one list per folder a window uses.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &["gif", "jpg", "jpeg", "png", "bmp", "tif", "tiff", "webp"];

/// The folder inside `images\` that windows use unless set to another one.
pub const DEFAULT_FOLDER: &str = "default";

/// Whether two folder names mean the same folder (Windows folder names ignore case).
pub fn same_folder(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The image folders under `images\`, each read when a window first uses it.
pub struct Libraries {
    root: PathBuf,
    /// Keyed by lowercased folder name.
    libraries: HashMap<String, Library>,
}

impl Libraries {
    pub fn new(root: PathBuf) -> Self {
        Self { root, libraries: HashMap::new() }
    }

    /// The `images\` folder holding the image folders.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The library for `folder`, read from disk on first use.
    pub fn get(&mut self, folder: &str) -> &Library {
        let root = &self.root;
        self.libraries.entry(folder.to_lowercase()).or_insert_with(|| Library::new(root.join(folder)))
    }

    /// The library for `folder` if it has been read; an unread one counts as empty.
    pub fn peek(&self, folder: &str) -> Option<&Library> {
        self.libraries.get(&folder.to_lowercase())
    }

    /// Re-reads the folders still in use and forgets the rest.
    pub fn rescan<'a>(&mut self, in_use: impl IntoIterator<Item = &'a str>) {
        let keep: Vec<String> = in_use.into_iter().map(str::to_lowercase).collect();
        self.libraries.retain(|key, _| keep.contains(key));
        for library in self.libraries.values_mut() {
            library.rescan();
        }
    }

    /// The image folders on disk: the default folder first, then the others in natural order.
    pub fn folder_names(&self) -> Vec<String> {
        let mut names: Vec<String> = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !same_folder(n, DEFAULT_FOLDER))
                .collect(),
            Err(_) => Vec::new(),
        };
        names.sort_by(|a, b| natural_cmp(a, b));
        names.insert(0, DEFAULT_FOLDER.to_string());
        names
    }
}

/// Moves image files lying directly in `images\` into `images\default\`, once: only while
/// the default folder doesn't exist yet. Returns how many files moved.
pub fn move_loose_images(root: &Path) -> Result<usize, String> {
    let default = root.join(DEFAULT_FOLDER);
    if default.exists() || !root.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir(&default).map_err(|e| format!("{}: {e}", default.display()))?;
    let loose: Vec<PathBuf> = std::fs::read_dir(root)
        .map_err(|e| format!("{}: {e}", root.display()))?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| is_image(p))
        .collect();
    let mut moved = 0;
    let mut errors = Vec::new();
    for path in loose {
        let Some(name) = path.file_name() else { continue };
        match std::fs::rename(&path, default.join(name)) {
            Ok(()) => moved += 1,
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    if errors.is_empty() { Ok(moved) } else { Err(errors.join("\n")) }
}

pub struct Library {
    dir: PathBuf,
    files: Vec<PathBuf>,
}

impl Library {
    pub fn new(dir: PathBuf) -> Self {
        let mut library = Self { dir, files: Vec::new() };
        library.rescan();
        library
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Re-reads the folder. A missing folder yields an empty library.
    pub fn rescan(&mut self) {
        let mut files: Vec<PathBuf> = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.path())
                .filter(|p| is_image(p))
                .collect(),
            Err(_) => Vec::new(),
        };
        files.sort_by(|a, b| compare_paths(a, b));
        self.files = files;
    }

    /// Every file once, starting with the one before `current` and going backwards.
    pub fn cycle_back_from(&self, current: Option<&Path>) -> impl Iterator<Item = &Path> {
        let n = self.files.len();
        // Index of the first file to yield, plus n so the subtraction below never underflows.
        let start = match current {
            Some(cur) => match self.index_of(cur) {
                Ok(i) | Err(i) => i + n.max(1) - 1,
            },
            None => n.max(1) - 1,
        };
        (0..n).map(move |k| self.files[(start + n - k) % n].as_path())
    }

    /// Every file once, starting with the one after `current` and wrapping around. If
    /// `current` is no longer in the library, starts with the first file sorting after it.
    pub fn cycle_from(&self, current: Option<&Path>) -> impl Iterator<Item = &Path> {
        let n = self.files.len();
        let start = match current {
            Some(cur) => match self.index_of(cur) {
                Ok(i) => i + 1,
                Err(insert_at) => insert_at,
            },
            None => 0,
        };
        (0..n).map(move |k| self.files[(start + k) % n].as_path())
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.index_of(path).is_ok()
    }

    fn index_of(&self, path: &Path) -> Result<usize, usize> {
        self.files.binary_search_by(|p| compare_paths(p, path))
    }
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn compare_paths(a: &Path, b: &Path) -> Ordering {
    let an = a.file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
    let bn = b.file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
    natural_cmp(&an, &bn).then_with(|| an.cmp(&bn))
}

/// Case-insensitive comparison where digit runs compare by numeric value.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = take_digits(&mut a);
                let nb = take_digits(&mut b);
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut s = String::new();
    while let Some(&c) = it.peek() {
        if !c.is_ascii_digit() {
            break;
        }
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib(names: &[&str]) -> Library {
        let mut files: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        files.sort_by(|a, b| compare_paths(a, b));
        Library { dir: PathBuf::new(), files }
    }

    #[test]
    fn natural_order() {
        let l = lib(&["img10.png", "IMG2.png", "b.jpg", "A.jpg", "img1.png"]);
        let names: Vec<_> = l.files.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(names, ["A.jpg", "b.jpg", "img1.png", "IMG2.png", "img10.png"]);
    }

    #[test]
    fn extension_filter() {
        assert!(is_image(Path::new("a.JPG")));
        assert!(is_image(Path::new("a.tiff")));
        assert!(!is_image(Path::new("a.7z")));
        assert!(!is_image(Path::new("filelist.txt")));
    }

    #[test]
    fn next_and_previous_wrap() {
        let l = lib(&["a.png", "b.png", "c.png"]);
        assert_eq!(l.cycle_from(Some(Path::new("c.png"))).next(), Some(Path::new("a.png")));
        assert_eq!(l.cycle_back_from(Some(Path::new("a.png"))).next(), Some(Path::new("c.png")));
        assert_eq!(l.cycle_from(None).next(), Some(Path::new("a.png")));
    }

    #[test]
    fn next_after_deleted_file() {
        let l = lib(&["a.png", "c.png"]);
        assert_eq!(l.cycle_from(Some(Path::new("b.png"))).next(), Some(Path::new("c.png")));
        assert_eq!(l.cycle_back_from(Some(Path::new("b.png"))).next(), Some(Path::new("a.png")));
    }

    #[test]
    fn loose_images_move_into_default_once() {
        let root = std::env::temp_dir().join(format!("my-images-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Space")).unwrap();
        for name in ["a.png", "b.JPG", "notes.txt"] {
            std::fs::write(root.join(name), b"x").unwrap();
        }
        assert_eq!(move_loose_images(&root).unwrap(), 2);
        assert!(root.join("default").join("a.png").is_file());
        assert!(root.join("default").join("b.JPG").is_file());
        assert!(root.join("notes.txt").is_file(), "only images move");
        // Once the default folder exists, loose images stay where they are.
        std::fs::write(root.join("c.png"), b"x").unwrap();
        assert_eq!(move_loose_images(&root).unwrap(), 0);
        assert!(root.join("c.png").is_file());

        let libraries = Libraries::new(root.clone());
        assert_eq!(libraries.folder_names(), ["default", "Space"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_images_folder_is_left_alone() {
        let root = std::env::temp_dir().join(format!("my-images-no-root-test-{}", std::process::id()));
        assert_eq!(move_loose_images(&root).unwrap(), 0);
        assert!(!root.exists());
        assert_eq!(Libraries::new(root).folder_names(), ["default"]);
    }

    #[test]
    fn empty_library() {
        let l = lib(&[]);
        assert_eq!(l.cycle_from(None).next(), None);
        assert_eq!(l.cycle_back_from(None).next(), None);
        assert_eq!(l.cycle_from(None).count(), 0);
    }
}
