//! Files that belong to the application, not to the person using it.
//!
//! The journal lives here. Rotating or erasing it is not a deletion of a
//! user file. `xtask check-deletions` allows those calls only in this module
//! and in `act.rs`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub(crate) fn append_line(path: &Path, line: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    finish_partial_line(&mut file)?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    sync_parent(path)
}

/// A crash can leave a line without its closing newline. The next record
/// would be glued to that fragment and could not be parsed.
fn finish_partial_line(file: &mut File) -> io::Result<()> {
    let length = file.metadata()?.len();
    if length == 0 {
        return Ok(());
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)?;
    if last[0] == b'\n' {
        return Ok(());
    }
    file.write_all(b"\n")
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

pub(crate) fn sync_containing_directory(path: &Path) -> io::Result<()> {
    sync_parent(path)
}

pub(crate) fn read_bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn read_text(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

/// Replace `path` by writing a temporary file in the same directory, syncing
/// it, then renaming. The previous file stays until the new one is in place.
pub(crate) fn rewrite_atomically(path: &Path, text: &str) -> io::Result<()> {
    rewrite_bytes_atomically(path, text.as_bytes())
}

/// Same as `rewrite_atomically`, for bytes that are not text.
pub(crate) fn rewrite_bytes_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_file(path, bytes, false)
}

pub(crate) fn rewrite_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_file(path, bytes, true)
}

fn replace_file(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = temporary_sibling(path);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    if private {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
    }
    let mut file = options.open(&temporary)?;
    let wrote = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = wrote {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    // `std::fs::rename` replaces an existing file, including on Windows
    // (`MoveFileExW`). A detour through a side file would leave a moment
    // with no journal.
    if let Err(error) = fs::rename(&temporary, path) {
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
    // Unique per call, not only per process: two threads may rewrite at once.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let call = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    name.push(format!(".{}.{call}.tmp", std::process::id()));
    path.with_file_name(name)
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

pub(crate) fn erase_one(path: &Path) -> io::Result<()> {
    remove_if_present(path)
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

/// Removes one of the tool's own files or folders for good, when
/// uninstalling. Refused outside `inside`, on a link, and on `inside`
/// itself: only what the tool wrote under its own folders goes.
pub(crate) fn remove_own(path: &Path, inside: &Path) -> io::Result<()> {
    if path == inside || !path.starts_with(inside) {
        return Err(io::Error::other(format!(
            "{} is not inside {}",
            path.display(),
            inside.display()
        )));
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if meta.file_type().is_symlink() {
        return Err(io::Error::other(format!("{} is a link", path.display())));
    }
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Removes a folder only when it is empty; a folder that still holds
/// something is left, and that is not an error.
pub(crate) fn remove_if_empty(folder: &Path) -> io::Result<()> {
    match fs::read_dir(folder) {
        Ok(mut entries) => {
            if entries.next().is_none() {
                fs::remove_dir(folder)
            } else {
                Ok(())
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Makes the folder a local socket will live in, and removes a socket left
/// there by a previous run. Anything at `path` that is not a socket is left
/// and reported.
#[cfg(unix)]
pub(crate) fn prepare_socket_place(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::FileTypeExt;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => fs::remove_file(path),
        Ok(_) => Err(io::Error::other(format!(
            "{} exists and is not a socket",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Lets only the owner, or everyone, connect to a socket.
#[cfg(unix)]
pub(crate) fn set_socket_access(path: &Path, everyone: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if everyone { 0o666 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(test)]
pub(crate) fn create_test_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

pub(crate) fn try_lock_schedule(places: &crate::Places) -> io::Result<Option<File>> {
    try_lock_in(&places.data_dir, "scheduled-scan.lock")
}

pub(crate) fn try_lock_in(folder: &Path, name: &str) -> io::Result<Option<File>> {
    use std::fs::TryLockError;
    fs::create_dir_all(folder)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join(name))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Reserve a fresh private directory before unpacking a verified release.
#[cfg(target_os = "macos")]
pub(crate) fn update_scratch(places: &crate::Places) -> io::Result<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let root = places.data_dir.join("updates");
    fs::create_dir_all(&root)?;
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| io::Error::other("no randomness"))?;
    let scratch = root.join(blake3::hash(&nonce).to_hex().as_str());
    fs::DirBuilder::new().mode(0o700).create(&scratch)?;
    Ok(scratch)
}

/// Signed archives contain only regular files directly under Contents/.
/// Reject links, links embedded in metadata, duplicates and extended headers.
#[cfg(target_os = "macos")]
pub(crate) fn extract_update(bytes: &[u8], root: &Path) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Component;

    const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
    let stream = flate2::read::GzDecoder::new(bytes).take(MAX_UNPACKED + 8 * 1024 * 1024);
    let mut archive = tar::Archive::new(stream);
    let mut remaining = MAX_UNPACKED;
    for (index, entry) in archive.entries()?.raw(true).enumerate() {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if index >= 10000
            || !entry.header().entry_type().is_file()
            || !path.starts_with("Contents")
            || !path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            || entry.size() > remaining
        {
            return Err(io::Error::other("invalid entry"));
        }
        remaining -= entry.size();
        let executable = entry.header().mode()? & 0o111 != 0;
        let path = root.join(path);
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(if executable { 0o755 } else { 0o644 })
            .open(path)?;
        if io::copy(&mut entry, &mut file)? != entry.size() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        file.sync_all()?;
    }
    Ok(())
}
