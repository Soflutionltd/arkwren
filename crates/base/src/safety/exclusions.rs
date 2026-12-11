use std::fs;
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

/// A missing file means the user has no exclusions. A present file that cannot
/// be read, or a line that is not a clean absolute path, stops the plan.
pub fn read_exclusions(path: &Path) -> Result<Vec<String>, ExclusionError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path).map_err(|error| ExclusionError::Unreadable {
        path: path.display().to_string(),
        detail: error.to_string(),
    })?;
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
