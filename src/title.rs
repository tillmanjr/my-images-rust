//! Turns an image file name into the display title shown in a frame's header.

use std::path::Path;

/// `BanditFro.JPG` -> `Bandit Fro`, `Sanctuary-Fountain.JPG` -> `Sanctuary Fountain`.
///
/// Rules: drop the extension, `-` and `_` become spaces, a space is inserted at
/// lower->Upper boundaries and at the end of an acronym (`HTMLFile` -> `HTML File`),
/// and runs of whitespace collapse to one space.
pub fn title_from_path(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    title_from_stem(&stem)
}

pub fn title_from_stem(stem: &str) -> String {
    let chars: Vec<char> = stem
        .chars()
        .map(|c| if c == '-' || c == '_' { ' ' } else { c })
        .collect();

    let mut out = String::with_capacity(chars.len() + 8);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let prev = chars[i - 1];
            let next_is_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || (prev.is_uppercase() && next_is_lower) {
                out.push(' ');
            }
        }
        out.push(c);
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camel_case_splits() {
        assert_eq!(title_from_stem("BanditFro"), "Bandit Fro");
        assert_eq!(title_from_stem("CrabnebulaHerschelAndHubble"), "Crabnebula Herschel And Hubble");
    }

    #[test]
    fn dashes_and_underscores_become_spaces() {
        assert_eq!(title_from_stem("Sanctuary-Fountain"), "Sanctuary Fountain");
        assert_eq!(title_from_stem("friends_forever_by_tosha_art"), "friends forever by tosha art");
        assert_eq!(title_from_stem("KirkAndHef_IMG_2386 -1"), "Kirk And Hef IMG 2386 1");
    }

    #[test]
    fn acronyms_stay_together() {
        assert_eq!(title_from_stem("IMG_0650"), "IMG 0650");
        assert_eq!(title_from_stem("TFF-Tesxts"), "TFF Tesxts");
        assert_eq!(title_from_stem("HTMLFile"), "HTML File");
    }

    #[test]
    fn whitespace_collapses() {
        assert_eq!(title_from_stem("Last-moment-she-was-mine "), "Last moment she was mine");
        assert_eq!(title_from_stem("Green Eye"), "Green Eye");
    }

    #[test]
    fn extension_is_dropped() {
        assert_eq!(title_from_path(Path::new(r"C:\x\images\Saturn.png")), "Saturn");
        assert_eq!(
            title_from_path(Path::new("MaCouerSwanLakeDyingSwan (Large).tif")),
            "Ma Couer Swan Lake Dying Swan (Large)"
        );
    }
}
