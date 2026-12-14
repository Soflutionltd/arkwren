use std::fs;
use std::io;
use std::path::Path;

use crate::safety::logical::{host_os, parse};

#[derive(Debug)]
pub enum ExclusionError {
    Unreadable { path: String, detail: String },
    Invalid { line: usize, detail: String },
}

impl std::fmt::Display for ExclusionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { path, detail } => {
                write!(formatter, "exclusions file {path} cannot be read: {detail}")
            }
            Self::Invalid { line, detail } => {
                write!(
                    formatter,
                    "exclusions file line {line} is invalid: {detail}"
                )
            }
        }
    }
}

/// Only the file itself being absent means the user has no exclusions. A
/// folder that cannot be entered, a broken link, a file that cannot be read,
/// or a line that is not a clean absolute path stops the plan.
pub fn read_exclusions(path: &Path) -> Result<Vec<String>, ExclusionError> {
    let unreadable = |detail: String| ExclusionError::Unreadable {
        path: path.display().to_string(),
        detail,
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A broken link also reads as NotFound. The entry itself must be gone.
            return match fs::symlink_metadata(path) {
                Ok(_) => Err(unreadable("the entry exists but leads nowhere".to_string())),
                Err(entry) if entry.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
                Err(entry) => Err(unreadable(entry.to_string())),
            };
        }
        Err(error) => return Err(unreadable(error.to_string())),
    };
    let mut paths = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parsed = parse(host_os(), trimmed);
        if parsed.lexical_fault() || !parsed.absolute {
            return Err(ExclusionError::Invalid {
                line: line_number,
                detail: "path must be absolute, without '..' or control characters".to_string(),
            });
        }
        paths.push(trimmed.to_string());
    }
    Ok(paths)
}
