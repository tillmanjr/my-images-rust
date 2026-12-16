//! The About box: version, build time and the folder this copy runs from.

use std::path::Path;

/// When the exe was built, in seconds since 1970 (UTC); stamped by build.rs.
pub fn built_unix() -> Option<u64> {
    option_env!("MY_IMAGES_BUILT_UNIX").and_then(|s| s.parse().ok())
}

/// A wall-clock time, to the minute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
}

pub fn about_text(version: &str, built_local: Option<ClockTime>, home: &Path) -> String {
    let built = match built_local {
        Some(t) => format!(
            "Built {:04}-{:02}-{:02} {:02}:{:02} (local time)",
            t.year, t.month, t.day, t.hour, t.minute
        ),
        None => "Built: unknown".to_string(),
    };
    format!("Version {version}\n{built}\nRunning from {}", home.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_version_build_time_and_folder() {
        let built = ClockTime { year: 2026, month: 12, day: 6, hour: 9, minute: 5 };
        let text = about_text("0.1.8", Some(built), Path::new(r"C:\Applications\my-images-rust"));
        assert_eq!(
            text,
            "Version 0.1.8\nBuilt 2026-12-06 09:05 (local time)\nRunning from C:\\Applications\\my-images-rust"
        );
    }

    #[test]
    fn unknown_build_time_is_said_plainly() {
        let text = about_text("0.1.8", None, Path::new(r"D:\Pictures"));
        assert!(text.contains("Built: unknown"), "{text}");
    }

    #[test]
    fn the_exe_carries_its_build_time() {
        let built = built_unix().expect("build.rs stamps the build time");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        // 2026-01-01T00:00:00Z
        assert!((1_767_225_600..=now).contains(&built), "built {built}, now {now}");
    }
}
