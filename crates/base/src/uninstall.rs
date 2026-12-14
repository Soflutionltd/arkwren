//! Removing the tool's own files. What can be rebuilt goes (settings,
//! exclusions, saved disk maps, rule packs, the list of seen startup
//! items). What a person may still need stays: the journal, the vault and
//! the folder trash (files that can be restored), the quarantine, the
//! copies taken before a maintenance task, and the log of changed settings.

use std::fs;
use std::path::{Path, PathBuf};

use crate::internal_files;
use crate::settings::Places;

/// Why a path is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    Journal,
    /// Holds files that can still be restored.
    Restorable,
    Quarantine,
    /// Copies taken before a maintenance task.
    Backups,
    /// Needed to set a changed setting back.
    SettingChanges,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallPlan {
    /// What is there now and would be removed.
    pub remove: Vec<PathBuf>,
    /// What is there now and stays.
    pub kept: Vec<(PathBuf, Kept)>,
}

fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn holds_something(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
}

fn settings_dir(places: &Places) -> Option<&Path> {
    places.settings_file.parent()
}

/// What an uninstall would remove and keep, from what is on disk now.
pub fn uninstall_plan(places: &Places) -> UninstallPlan {
    let data = &places.data_dir;
    let remove = [
        places.settings_file.clone(),
        places.exclusions_file.clone(),
        places.indexes.clone(),
        places.rule_packs.clone(),
        data.join("persistence-seen.txt"),
    ]
    .into_iter()
    .filter(|path| present(path))
    .collect();
    let mut kept = Vec::new();
    for journal in [
        places.journal.clone(),
        internal_files::rotated_path(&places.journal),
    ] {
        if present(&journal) {
            kept.push((journal, Kept::Journal));
        }
    }
    for (folder, reason) in [
        (places.vault.clone(), Kept::Restorable),
        (places.folder_trash.clone(), Kept::Restorable),
        (places.quarantine.clone(), Kept::Quarantine),
        (data.join("maintenance-backups"), Kept::Backups),
    ] {
        if holds_something(&folder) {
            kept.push((folder, reason));
        }
    }
    let changes = data.join("privacy-changes.jsonl");
    if present(&changes) {
        kept.push((changes, Kept::SettingChanges));
    }
    UninstallPlan { remove, kept }
}

/// Removes exactly the paths of `plan.remove`, each checked to be inside
/// one of the tool's two folders, then the folders left empty. Returns
/// what was removed.
pub fn uninstall(places: &Places, plan: &UninstallPlan) -> Result<Vec<PathBuf>, String> {
    let roots: Vec<&Path> = std::iter::once(places.data_dir.as_path())
        .chain(settings_dir(places))
        .collect();
    let mut removed = Vec::new();
    for path in &plan.remove {
        let Some(root) = roots.iter().find(|root| path.starts_with(root)) else {
            return Err(format!("{} is not one of the tool's files", path.display()));
        };
        internal_files::remove_own(path, root)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        removed.push(path.clone());
    }
    for folder in [
        places.vault.as_path(),
        places.folder_trash.as_path(),
        places.quarantine.as_path(),
    ]
    .into_iter()
    .chain(roots.iter().copied())
    {
        internal_files::remove_if_empty(folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    Ok(removed)
}
