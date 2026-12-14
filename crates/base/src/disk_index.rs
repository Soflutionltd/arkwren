//! A saved map of folder totals, to see what grew between two measures.
//!
//! One index per measured folder, in `Places::indexes`, named by the blake3
//! hash of the folder's path. Saving keeps the previous index next to it, so
//! the last two measures can always be compared. An index holds folder totals
//! only, never file names.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::DiskUsage;
use crate::internal_files;

pub const INDEX_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskIndex {
    pub format: u32,
    /// The measured folder, as given.
    pub root: String,
    /// Seconds since the Unix epoch.
    pub taken_at: u64,
    pub allocated: u64,
    pub files: u64,
    /// Every folder, by its path under the root (`/` between names, empty for the root).
    pub folders: Vec<IndexedFolder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexedFolder {
    pub path: String,
    pub allocated: u64,
    pub files: u64,
}

/// How one folder changed between two indexes. A folder that appeared has
/// `before` 0; one that is gone has `after` 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderChange {
    pub path: String,
    pub before: u64,
    pub after: u64,
}

impl FolderChange {
    #[must_use]
    pub fn growth(&self) -> i128 {
        i128::from(self.after) - i128::from(self.before)
    }
}

impl DiskUsage {
    /// The index of this measure, taken at `taken_at` (Unix seconds).
    #[must_use]
    pub fn index(&self, taken_at: u64) -> DiskIndex {
        let mut folders: Vec<IndexedFolder> = self
            .every_folder()
            .map(|folder| IndexedFolder {
                path: relative_text(&self.root, &folder.path),
                allocated: folder.allocated,
                files: folder.files,
            })
            .collect();
        folders.sort_by(|left, right| left.path.cmp(&right.path));
        DiskIndex {
            format: INDEX_FORMAT,
            root: self.root.to_string_lossy().into_owned(),
            taken_at,
            allocated: self.allocated,
            files: self.files,
            folders,
        }
    }
}

fn relative_text(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|relative| {
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default()
}

/// Where the index of `root` lives, and where its previous one is kept.
#[must_use]
pub fn index_paths(indexes: &Path, root: &Path) -> (PathBuf, PathBuf) {
    let name = blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex();
    (
        indexes.join(format!("{name}.json")),
        indexes.join(format!("{name}.previous.json")),
    )
}

/// Saves `index`; the index it replaces becomes the previous one and is returned.
pub fn save_index(indexes: &Path, index: &DiskIndex) -> Result<Option<DiskIndex>, String> {
    let (current, previous) = index_paths(indexes, Path::new(&index.root));
    let before = load(&current)?;
    if let Some(before) = &before {
        let text = serde_json::to_string(before).map_err(|error| error.to_string())?;
        internal_files::rewrite_atomically(&previous, &text)
            .map_err(|error| format!("{}: {error}", previous.display()))?;
    }
    let text = serde_json::to_string(index).map_err(|error| error.to_string())?;
    internal_files::rewrite_atomically(&current, &text)
        .map_err(|error| format!("{}: {error}", current.display()))?;
    Ok(before)
}

/// The saved index of `root`, if any.
pub fn load_index(indexes: &Path, root: &Path) -> Result<Option<DiskIndex>, String> {
    load(&index_paths(indexes, root).0)
}

fn load(path: &Path) -> Result<Option<DiskIndex>, String> {
    let text =
        internal_files::read_text(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if text.is_empty() {
        return Ok(None);
    }
    let index: DiskIndex =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    if index.format != INDEX_FORMAT {
        return Err(format!(
            "{}: index format {} is not {INDEX_FORMAT}",
            path.display(),
            index.format
        ));
    }
    Ok(Some(index))
}

/// The folders whose size changed, largest change first, `limit` at most.
/// A folder inside one that appeared or vanished is left out: its parent says it.
#[must_use]
pub fn compare(before: &DiskIndex, after: &DiskIndex, limit: usize) -> Vec<FolderChange> {
    use std::collections::BTreeMap;
    let old: BTreeMap<&str, u64> = before
        .folders
        .iter()
        .map(|folder| (folder.path.as_str(), folder.allocated))
        .collect();
    let new: BTreeMap<&str, u64> = after
        .folders
        .iter()
        .map(|folder| (folder.path.as_str(), folder.allocated))
        .collect();
    let parent_in = |map: &BTreeMap<&str, u64>, path: &str| {
        path.rsplit_once('/')
            .is_none_or(|(parent, _)| map.contains_key(parent))
    };
    let mut changes: Vec<FolderChange> = Vec::new();
    for (path, after_bytes) in &new {
        let before_bytes = old.get(path).copied();
        if before_bytes.is_none() && !parent_in(&old, path) {
            continue;
        }
        let before_bytes = before_bytes.unwrap_or(0);
        if before_bytes != *after_bytes {
            changes.push(FolderChange {
                path: (*path).to_string(),
                before: before_bytes,
                after: *after_bytes,
            });
        }
    }
    for (path, before_bytes) in &old {
        if !new.contains_key(path) && parent_in(&new, path) {
            changes.push(FolderChange {
                path: (*path).to_string(),
                before: *before_bytes,
                after: 0,
            });
        }
    }
    changes.sort_by(|left, right| {
        right
            .growth()
            .abs()
            .cmp(&left.growth().abs())
            .then_with(|| left.path.cmp(&right.path))
    });
    changes.into_iter().take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(folders: &[(&str, u64)]) -> DiskIndex {
        DiskIndex {
            format: INDEX_FORMAT,
            root: "/r".to_string(),
            taken_at: 0,
            allocated: folders.first().map_or(0, |folder| folder.1),
            files: 0,
            folders: folders
                .iter()
                .map(|(path, allocated)| IndexedFolder {
                    path: (*path).to_string(),
                    allocated: *allocated,
                    files: 0,
                })
                .collect(),
        }
    }

    #[test]
    fn changes_are_sorted_and_new_trees_are_reported_once() {
        let before = index(&[("", 100), ("a", 60), ("b", 40), ("gone", 0), ("gone/x", 0)]);
        let after = index(&[
            ("", 300),
            ("a", 60),
            ("b", 10),
            ("new", 230),
            ("new/deep", 200),
        ]);
        let changes = compare(&before, &after, 10);
        let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
        assert_eq!(paths, ["new", "", "b", "gone"]);
        assert_eq!(changes[2].growth(), -30);
        assert_eq!(compare(&before, &after, 1).len(), 1);
    }

    #[test]
    fn a_vanished_folder_is_reported_without_its_children() {
        let before = index(&[("", 100), ("old", 90), ("old/inner", 80)]);
        let after = index(&[("", 10)]);
        let paths: Vec<String> = compare(&before, &after, 10)
            .into_iter()
            .map(|change| change.path)
            .collect();
        assert_eq!(paths, ["", "old"]);
    }
}
