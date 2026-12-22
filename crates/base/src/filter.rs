//! A compiled query shared by the desktop and command line. No shell, regex or disk access.
use std::{
    path::Path,
    time::{Duration, SystemTime},
};

#[derive(Default, Debug, Clone)]
pub struct FileFilter {
    names: Vec<String>,
    folders: Vec<String>,
    extensions: Vec<String>,
    kinds: Vec<&'static [&'static str]>,
    min: Option<u64>,
    max: Option<u64>,
    before: Option<SystemTime>,
    after: Option<SystemTime>,
}

fn amount(text: &str) -> Option<u64> {
    for (unit, factor) in [
        ("gib", 1 << 30),
        ("mib", 1 << 20),
        ("kib", 1 << 10),
        ("gb", 1_000_000_000),
        ("mb", 1_000_000),
        ("kb", 1000),
        ("b", 1),
        ("", 1),
    ] {
        if let Some(n) = text.strip_suffix(unit) {
            return n.parse::<u64>().ok()?.checked_mul(factor);
        }
    }
    None
}

impl FileFilter {
    /// All words must match. Repeated extensions and types form an inclusive list per field.
    pub fn parse(query: &str, now: SystemTime) -> Option<Self> {
        let mut filter = Self::default();
        for word in query.to_lowercase().split_whitespace() {
            let Some((field, value)) = word.split_once(':') else {
                filter.names.push(word.to_owned());
                continue;
            };
            if value.is_empty() {
                return None;
            }
            let age = || {
                now.checked_sub(Duration::from_secs(
                    value
                        .strip_suffix('d')?
                        .parse::<u64>()
                        .ok()?
                        .checked_mul(86400)?,
                ))
            };
            match field {
                "ext" => {
                    let ext = value.strip_prefix('.').unwrap_or(value);
                    if ext.is_empty() || ext.contains(['/', '\\', '.']) {
                        return None;
                    }
                    filter.extensions.push(ext.to_owned());
                }
                "folder" => filter.folders.push(value.to_owned()),
                "type" => filter.kinds.push(match value {
                    "video" => &["mp4", "m4v", "mov", "mkv", "avi", "webm", "mpg", "mpeg"],
                    "image" => &[
                        "jpg", "jpeg", "png", "heic", "heif", "webp", "avif", "tiff", "dng", "gif",
                        "svg",
                    ],
                    "audio" => &["mp3", "wav", "aac", "flac", "m4a", "ogg", "aiff"],
                    "archive" => &["zip", "rar", "7z", "gz", "tar", "bz2", "xz", "zst"],
                    "document" => &[
                        "pdf", "doc", "docx", "odt", "pages", "txt", "md", "xls", "xlsx", "csv",
                        "ppt", "pptx",
                    ],
                    "installer" => &["pkg", "dmg", "msi", "deb", "rpm"],
                    _ => return None,
                }),
                "min" if filter.min.is_none() => filter.min = Some(amount(value)?),
                "max" if filter.max.is_none() => filter.max = Some(amount(value)?),
                "older" if filter.before.is_none() => filter.before = Some(age()?),
                "newer" if filter.after.is_none() => filter.after = Some(age()?),
                _ => return None,
            }
        }
        if filter.min.zip(filter.max).is_some_and(|(lo, hi)| lo > hi)
            || filter
                .after
                .zip(filter.before)
                .is_some_and(|(lo, hi)| lo >= hi)
        {
            return None;
        }
        Some(filter)
    }
    pub fn matches(&self, path: &Path, bytes: u64, modified: Option<SystemTime>) -> bool {
        if self.min.is_some_and(|n| bytes < n)
            || self.max.is_some_and(|n| bytes > n)
            || self
                .before
                .is_some_and(|date| modified.is_none_or(|t| t >= date))
            || self
                .after
                .is_some_and(|date| modified.is_none_or(|t| t <= date))
        {
            return false;
        }
        if !self.extensions.is_empty() || !self.kinds.is_empty() {
            let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                return false;
            };
            if !self.extensions.is_empty()
                && !self.extensions.iter().any(|e| ext.eq_ignore_ascii_case(e))
            {
                return false;
            }
            if !self.kinds.is_empty()
                && !self
                    .kinds
                    .iter()
                    .any(|group| group.iter().any(|e| ext.eq_ignore_ascii_case(e)))
            {
                return false;
            }
        }
        if !self.names.is_empty() {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            if !self.names.iter().all(|word| name.contains(word)) {
                return false;
            }
        }
        if !self.folders.is_empty() {
            let folder = path
                .parent()
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .to_lowercase();
            if !self.folders.iter().all(|word| folder.contains(word)) {
                return false;
            }
        }
        true
    }
}

impl crate::InstalledApp {
    pub fn matches_query(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let text = format!(
            "{} {} {}",
            self.name,
            self.bundle_id.as_deref().unwrap_or_default(),
            self.path.display()
        )
        .to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|term| text.contains(term))
    }
    /// Only match a verified signing identity, never infer a publisher from a filename.
    pub fn matches_publisher(&self, query: &str) -> bool {
        let name = match crate::signing_of(&self.path) {
            crate::Signing::Apple => "Apple".to_string(),
            crate::Signing::Developer { authority, team } => format!("{authority} {team}"),
            _ => return false,
        };
        !query.trim().is_empty() && name.to_lowercase().contains(&query.trim().to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combine_fields_and_reject_unknowns() {
        let now = SystemTime::now();
        let file = Path::new("Videos/Summer/Trip.MOV");
        let filter = FileFilter::parse(
            "trip type:video folder:summer ext:mov min:1mb max:2MiB older:30d newer:90d",
            now,
        )
        .expect("query");
        assert!(filter.matches(
            file,
            1_000_000,
            now.checked_sub(Duration::from_secs(31 * 86400))
        ));
        assert!(!filter.matches(file, 1_000_000, None));
        assert!(!filter.matches(file, 1_000_000, Some(now)));
        assert!(!filter.matches(file, 99, now.checked_sub(Duration::from_secs(31 * 86400))));
        for bad in [
            "min:4TB",
            "older:12",
            "type:unknown",
            "ext:.",
            "min:4gb max:4mb",
            "min:18446744073709551615gb",
            "min:1 min:2",
            "newer:5d older:20d",
        ] {
            assert!(FileFilter::parse(bad, now).is_none());
        }
    }
}
