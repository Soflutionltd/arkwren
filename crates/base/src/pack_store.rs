//! Where the rule pack is kept: the pack in use and the one before it, so
//! an update can be undone. This module stores bytes only; the security
//! crate checks a pack's signature and version before handing it here.

use std::path::{Path, PathBuf};

use crate::internal_files;

fn places(folder: &Path) -> (PathBuf, PathBuf) {
    (
        folder.join("rules.pack"),
        folder.join("rules.previous.pack"),
    )
}

/// The pack in use and the previous one, each if present.
#[derive(Debug, Default)]
pub struct StoredPacks {
    pub current: Option<Vec<u8>>,
    pub previous: Option<Vec<u8>>,
}

pub fn stored_packs(folder: &Path) -> Result<StoredPacks, String> {
    let (current, previous) = places(folder);
    let read = |path: &Path| {
        internal_files::read_bytes(path).map_err(|error| format!("{}: {error}", path.display()))
    };
    Ok(StoredPacks {
        current: read(&current)?,
        previous: read(&previous)?,
    })
}

/// Puts `pack` in use; the pack it replaces becomes the previous one.
pub fn store_pack(folder: &Path, pack: &[u8]) -> Result<(), String> {
    let (current, previous) = places(folder);
    let write = |path: &Path, bytes: &[u8]| {
        internal_files::rewrite_bytes_atomically(path, bytes)
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    if let Some(before) = stored_packs(folder)?.current {
        write(&previous, &before)?;
    }
    write(&current, pack)
}

/// Swaps the pack in use and the previous one. Refused when there is no
/// previous pack.
pub fn swap_packs(folder: &Path) -> Result<(), String> {
    let (current, previous) = places(folder);
    let stored = stored_packs(folder)?;
    let (Some(now), Some(before)) = (stored.current, stored.previous) else {
        return Err("there is no previous rule pack to go back to".to_string());
    };
    let write = |path: &Path, bytes: &[u8]| {
        internal_files::rewrite_bytes_atomically(path, bytes)
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    write(&current, &before)?;
    write(&previous, &now)
}
