use std::alloc::{Layout, alloc, dealloc};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::mem::{align_of, offset_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::ptr;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle,
};

/// Rename the object behind `source` into `destination_directory`.
///
/// `source` must already be open on the object itself (opened with
/// `FILE_FLAG_OPEN_REPARSE_POINT`), and the caller must have compared that
/// handle's identity with the plan. An existing destination name is left
/// untouched: `ReplaceIfExists` is false.
///
/// The name is one path component. Separators, `.`, `..`, a trailing dot or
/// space, and an empty name are rejected before the system call.
pub fn rename_opened_no_replace(
    source: &File,
    destination_directory: &File,
    new_name: &OsStr,
) -> io::Result<()> {
    let wide = wide_name(new_name)?;
    let offset = offset_of!(FILE_RENAME_INFO, FileName);
    let name_bytes = wide
        .len()
        .checked_mul(2)
        .ok_or_else(|| io::Error::other("rename name is too long"))?;
    let size = offset
        .checked_add(name_bytes)
        .and_then(|sum| sum.checked_add(2))
        .ok_or_else(|| io::Error::other("rename name is too long"))?;
    let size_u32 = u32::try_from(size).map_err(|_| io::Error::other("rename name is too long"))?;
    let name_bytes_u32 =
        u32::try_from(name_bytes).map_err(|_| io::Error::other("rename name is too long"))?;
    let layout = Layout::from_size_align(size, align_of::<FILE_RENAME_INFO>())
        .map_err(|_| io::Error::other("rename buffer is not aligned"))?;
    let source_handle = source.as_raw_handle() as HANDLE;
    let directory_handle = destination_directory.as_raw_handle() as HANDLE;

    // SAFETY: `layout` describes a buffer at least as large as FILE_RENAME_INFO
    // plus the wide name and one UTF-16 NUL, and it is aligned for that struct.
    // The buffer is allocated here, written, passed to the call, and freed
    // before this block ends, so nothing keeps a pointer to it. `FileNameLength`
    // is the name size in bytes and does not include the NUL. `ReplaceIfExists`
    // is 0, so a name that already exists is not overwritten. Both handles
    // belong to the borrowed `File` values, which the caller keeps alive for
    // this call, and this function does not close them.
    unsafe {
        let buffer = alloc(layout);
        if buffer.is_null() {
            return Err(io::Error::other("out of memory"));
        }
        ptr::write_bytes(buffer, 0, size);
        let info = buffer.cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.ReplaceIfExists = 0;
        (*info).RootDirectory = directory_handle;
        (*info).FileNameLength = name_bytes_u32;
        let name_dst = ptr::addr_of_mut!((*info).FileName).cast::<u16>();
        ptr::copy_nonoverlapping(wide.as_ptr(), name_dst, wide.len());
        ptr::write(name_dst.add(wide.len()), 0);
        let status =
            SetFileInformationByHandle(source_handle, FileRenameInfo, buffer.cast(), size_u32);
        let error = if status == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        dealloc(buffer, layout);
        match error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn wide_name(name: &OsStr) -> io::Result<Vec<u16>> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "rename name is empty or relative",
        ));
    }
    let text = name.to_string_lossy();
    if text.ends_with([' ', '.'])
        || text.contains(['/', '\\', ':', '\0'])
        || text.chars().any(|character| character.is_control())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "rename name is not a single plain component",
        ));
    }
    let wide: Vec<u16> = name.encode_wide().collect();
    if wide.is_empty() || wide.contains(&0) || wide.len() > 255 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "rename name is empty, contains NUL, or is longer than 255 units",
        ));
    }
    Ok(wide)
}
