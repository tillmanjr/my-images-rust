//! Turns an image file name into the display title shown in a frame's header.

use serde::Deserialize;
use std::path::Path;

/// The file in an image folder that replaces the default title rule for that folder.
pub const RULES_FILE: &str = "titles.toml";

/// A folder's own title rules, read from its `titles.toml`:
///
/// ```toml
/// rules = [["_", ", "], ["-", " "], ["DOG", "D.O.G."]]
/// ```
///
/// Each pair is `[from, to]`. The file name is walked from the start; at each position
/// the rules are tried in order and the first whose `from` starts there writes its `to`
/// and skips past the match. Where none matches, the character is kept as it is.
#[derive(Debug, Default, Deserialize, PartialEq)]
pub struct TitleRules {
    rules: Vec<(String, String)>,
}

impl TitleRules {
    /// The rules in `dir`'s `titles.toml`; `None` when there is no file, it can't be read,
    /// or it has no usable rules.
    pub fn load(dir: &Path) -> Option<Self> {
        let path = dir.join(RULES_FILE);
        let text = std::fs::read_to_string(&path).ok()?;
        match Self::parse(&text) {
            Ok(rules) if !rules.rules.is_empty() => Some(rules),
            Ok(_) => None,
            Err(e) => {
                eprintln!("Ignoring unreadable {}: {e}", path.display());
                None
            }
        }
    }

    fn parse(text: &str) -> Result<Self, toml::de::Error> {
        let mut rules: Self = toml::from_str(text)?;
        // An empty `from` would match everywhere without moving on.
        rules.rules.retain(|(from, _)| !from.is_empty());
        Ok(rules)
    }

    pub fn apply(&self, stem: &str) -> String {
        let mut out = String::with_capacity(stem.len() + 8);
        let mut rest = stem;
        while let Some(c) = rest.chars().next() {
            match self.rules.iter().find(|(from, _)| rest.starts_with(from.as_str())) {
                Some((from, to)) => {
                    out.push_str(to);
                    rest = &rest[from.len()..];
                }
                None => {
                    out.push(c);
                    rest = &rest[c.len_utf8()..];
                }
            }
        }
        out
    }
}

/// The title for an image: its folder's own rules if it has any, else the default rule
/// (`title_from_stem`). Either way the extension is dropped first.
pub fn title_from_path(path: &Path, rules: Option<&TitleRules>) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match rules {
        Some(rules) => rules.apply(&stem),
        None => title_from_stem(&stem),
    }
}

/// The default rule. `BanditFro` -> `Bandit Fro`, `Sanctuary-Fountain` -> `Sanctuary Fountain`.
///
/// `-` and `_` become spaces, a space is inserted at lower->Upper boundaries and at the
/// end of an acronym (`HTMLFile` -> `HTML File`), and runs of whitespace collapse to one
/// space.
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
        assert_eq!(title_from_path(Path::new(r"C:\x\images\Saturn.png"), None), "Saturn");
        assert_eq!(
            title_from_path(Path::new("MaCouerSwanLakeDyingSwan (Large).tif"), None),
            "Ma Couer Swan Lake Dying Swan (Large)"
        );
    }

    fn concert_rules() -> TitleRules {
        TitleRules::parse(r#"rules = [["_", ", "], ["-", " "], ["DOG", "D.O.G."]]"#).unwrap()
    }

    #[test]
    fn folder_rules_apply_in_order() {
        let rules = concert_rules();
        assert_eq!(rules.apply("DOG-Live_Fillmore_1999"), "D.O.G. Live, Fillmore, 1999");
        assert_eq!(rules.apply("Dogs-and-DOGS"), "Dogs and D.O.G.S");
    }

    #[test]
    fn folder_rules_replace_the_default() {
        // No camel-case splitting or whitespace collapsing: only the folder's rules.
        let rules = concert_rules();
        assert_eq!(title_from_path(Path::new(r"C:\x\TheBand--Tour.jpg"), Some(&rules)), "TheBand  Tour");
    }

    #[test]
    fn earlier_rule_wins_at_the_same_position() {
        let rules = TitleRules::parse(r#"rules = [["D", "d"], ["DOG", "D.O.G."]]"#).unwrap();
        assert_eq!(rules.apply("DOG"), "dOG");
    }

    #[test]
    fn empty_from_is_dropped_and_non_ascii_is_kept() {
        let rules = TitleRules::parse(r#"rules = [["", "x"], ["é", "e"]]"#).unwrap();
        assert_eq!(rules.apply("Café_Olé"), "Cafe_Ole");
    }

    #[test]
    fn bad_rules_file_is_an_error() {
        assert!(TitleRules::parse(r#"rules = [["_"]]"#).is_err());
        assert!(TitleRules::parse("rules = 3").is_err());
    }

    #[test]
    fn rules_file_is_read_from_the_folder() {
        let dir = std::env::temp_dir().join(format!("my-images-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(TitleRules::load(&dir), None);
        std::fs::write(dir.join(RULES_FILE), "rules = [[\"_\", \", \"]]").unwrap();
        assert_eq!(TitleRules::load(&dir).unwrap().apply("a_b"), "a, b");
        std::fs::write(dir.join(RULES_FILE), "rules = []").unwrap();
        assert_eq!(TitleRules::load(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
