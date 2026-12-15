use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::safety::check::FsFacts;

/// Reads metadata without following links and without reading file contents.
/// A dataless cloud file is reported and not opened, so the system is not asked
/// to download it. The resolved target of a link is kept only so a later check
/// can add refusals. It is never used to authorize the original path.
pub fn inspect_path(path: &Path, scope: &Path) -> io::Result<FsFacts> {
    inspect_entry(path, scope, false)
}

/// File-provider access is only for a user-selected read-only scan. Cleanup
/// and quarantine continue to use inspect_path and reject placeholders.
pub fn inspect_cloud_scan_path(path: &Path, scope: &Path) -> io::Result<FsFacts> {
    inspect_entry(path, scope, true)
}

fn inspect_entry(path: &Path, scope: &Path, cloud_scan: bool) -> io::Result<FsFacts> {
    let mut facts = FsFacts::same_disk();
    let meta = fs::symlink_metadata(path)?;
    if !cloud_scan && cloud_placeholder(&meta) {
        facts.cloud_placeholder = true;
        facts.same_filesystem = false;
        return Ok(facts);
    }
    if is_link(&meta) {
        facts.symlink = true;
        facts.resolved_target = Some(display_target(&link_target(path)?)?);
    }
    remember_ancestors(path, &mut facts, cloud_scan)?;
    if facts.cloud_placeholder || facts.symlink {
        facts.same_filesystem = false;
        return Ok(facts);
    }
    facts.same_filesystem = same_device(path, scope)?;
    if !cloud_scan && meta.is_dir() && fs::symlink_metadata(path.join(".git")).is_ok() {
        facts.contains_repository = true;
    }
    Ok(facts)
}

fn remember_ancestors(path: &Path, facts: &mut FsFacts, cloud_scan: bool) -> io::Result<()> {
    let mut cursor = path.to_path_buf();
    while cursor.pop() {
        if cursor.as_os_str().is_empty() {
            break;
        }
        let meta = fs::symlink_metadata(&cursor)?;
        if !cloud_scan && cloud_placeholder(&meta) {
            facts.cloud_placeholder = true;
            return Ok(());
        }
        if is_link(&meta) {
            facts.ancestor_symlink = true;
            if facts.resolved_target.is_none() {
                let suffix = path.strip_prefix(&cursor).map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "ancestor is not a prefix of the path",
                    )
                })?;
                let target = link_target(&cursor)?.join(suffix);
                facts.resolved_target = Some(display_target(&target)?);
            }
        }
    }
    Ok(())
}

fn link_target(path: &Path) -> io::Result<PathBuf> {
    let target = fs::read_link(path)?;
    if target.is_absolute() {
        Ok(target)
    } else {
        match path.parent() {
            Some(parent) => Ok(parent.join(target)),
            None => Ok(target),
        }
    }
}

fn display_target(path: &Path) -> io::Result<String> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "link target is not utf-8"))
}

fn is_link(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink() || windows_reparse(meta)
}

fn windows_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = meta;
        false
    }
}

/// `UF_DATALESS` from Apple's `stat(2)`. Set on an iCloud placeholder.
pub fn macos_dataless(flags: u32) -> bool {
    const UF_DATALESS: u32 = 0x4000_0000;
    flags & UF_DATALESS != 0
}

/// Cloud-recall attributes from Microsoft's file-attribute documentation.
pub fn windows_cloud_attributes(attributes: u32) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attributes
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

pub(crate) fn cloud_placeholder(meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        macos_dataless(meta.st_flags())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        windows_cloud_attributes(meta.file_attributes())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = meta;
        false
    }
}

fn same_device(path: &Path, scope: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let path_device = fs::symlink_metadata(path)?.dev();
        let scope_device = fs::symlink_metadata(scope)?.dev();
        Ok(path_device == scope_device)
    }
    #[cfg(windows)]
    {
        Ok(volume_serial(path)? == volume_serial(scope)?)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, scope);
        Ok(false)
    }
}

#[cfg(windows)]
fn volume_serial(path: &Path) -> io::Result<u64> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    // CreateFile flags from Microsoft's CreateFileW documentation.
    // OPEN_REPARSE_POINT does not follow a junction. BACKUP_SEMANTICS opens a directory.
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let handle = winapi_util::Handle::from_file(file);
    let information = winapi_util::file::information(&handle)?;
    Ok(information.volume_serial_number())
}
