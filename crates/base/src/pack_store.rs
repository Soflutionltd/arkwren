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

/// Serialize the read/verify/write sequence across desktop instances.
pub fn lock_packs(folder: &Path) -> std::io::Result<Option<std::fs::File>> {
    internal_files::try_lock_in(folder, "rules.lock")
}

fn slot_path(folder: &Path, slot: usize) -> PathBuf {
    folder.join(format!("rules-{slot}.pack"))
}

pub fn read_rule_slot(
    folder: &Path,
    slot: usize,
    limit: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::{Error, ErrorKind, Read};
    let path = slot_path(folder, slot);
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(Error::other("invalid rule slot"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::other("oversized rule slot"));
    }
    Ok(Some(bytes))
}

pub fn write_rule_slot(folder: &Path, slot: usize, bytes: &[u8]) -> std::io::Result<()> {
    internal_files::rewrite_bytes_atomically(&slot_path(folder, slot), bytes)
}

/// Preserve the last accepted version even when the cached bytes are lost.
pub fn rule_floor(folder: &Path) -> std::io::Result<u64> {
    let path = folder.join("accepted-version");
    match std::fs::File::open(path) {
        Ok(mut f) => {
            use std::io::Read;
            let mut value = [0; 8];
            f.read_exact(&mut value)?;
            Ok(u64::from_le_bytes(value))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}
pub fn record_rule_floor(folder: &Path, version: u64) -> std::io::Result<()> {
    internal_files::rewrite_bytes_atomically(
        &folder.join("accepted-version"),
        &version.to_le_bytes(),
    )
}
