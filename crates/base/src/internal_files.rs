//! Files that belong to the application, not to the person using it.
//!
//! The journal lives here. Rotating or erasing it is not a deletion of a
//! user file. `xtask check-deletions` allows those calls only in this module
//! and in `act.rs`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

pub(crate) fn append_line(path: &Path, line: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    sync_parent(path)
}

/// The directory entry has to reach disk too, otherwise a crash can lose the
/// line that was just synced inside the file.
///
/// On Windows, `FlushFileBuffers` rejects a handle that was not opened with
/// `GENERIC_WRITE`. A directory also needs `FILE_FLAG_BACKUP_SEMANTICS`.
/// The error is returned: a journal that cannot be flushed does not count as
/// written.
fn sync_parent(path: &Path) -> io::Result<()> {
    let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Ok(());
    };
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    {
        options.read(true);
    }
    let directory = options.open(parent)?;
    directory.sync_all()
}

pub(crate) fn read_text(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

/// Replace `path` by writing a temporary file in the same directory, syncing
/// it, then renaming. The previous file is not removed until the new one is
/// in place. The receipt file is never passed here.
pub(crate) fn rewrite_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = temporary_sibling(path);
    let wrote = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = wrote {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = replace_with(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    sync_parent(path)
}

fn temporary_sibling(path: &Path) -> std::path::PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}

fn replace_with(temporary: &Path, path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path).is_err() {
        return fs::rename(temporary, path);
    }
    #[cfg(unix)]
    {
        fs::rename(temporary, path)
    }
    #[cfg(windows)]
    {
        // Windows does not replace the destination of a rename. Move the
        // current file aside first, and put it back if the new name fails.
        let aside = temporary_sibling(path).with_extension("aside");
        if fs::symlink_metadata(&aside).is_ok() {
            fs::remove_file(&aside)?;
        }
        fs::rename(path, &aside)?;
        if let Err(error) = fs::rename(temporary, path) {
            let _ = fs::rename(&aside, path);
            return Err(error);
        }
        fs::remove_file(&aside)
    }
}

/// Keep one older copy when the journal grows past `max_bytes`.
pub(crate) fn rotate_if_larger(path: &Path, max_bytes: u64) -> io::Result<()> {
    let length = match fs::symlink_metadata(path) {
        Ok(meta) => meta.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if length <= max_bytes {
        return Ok(());
    }
    let previous = rotated_path(path);
    if fs::symlink_metadata(&previous).is_ok() {
        fs::remove_file(&previous)?;
    }
    fs::rename(path, previous)
}

pub(crate) fn erase(path: &Path) -> io::Result<()> {
    remove_if_present(path)?;
    remove_if_present(&rotated_path(path))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn rotated_path(path: &Path) -> std::path::PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".1");
    path.with_file_name(name)
}
