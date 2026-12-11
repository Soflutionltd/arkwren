use std::alloc::{Layout, alloc, dealloc};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::mem::{align_of, offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::ptr;

use windows_sys::Wdk::Storage::FileSystem::{
    FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
};
use windows_sys::Win32::Foundation::{
    HANDLE, RtlNtStatusToDosError, STATUS_NOT_SAME_DEVICE, STATUS_OBJECT_NAME_COLLISION,
    STATUS_SUCCESS,
};
use windows_sys::Win32::System::IO::{IO_STATUS_BLOCK, IO_STATUS_BLOCK_0};

/// Rename the object behind `source` into `destination_directory`.
///
/// `source` must already be open on the object itself (opened with
/// `FILE_FLAG_OPEN_REPARSE_POINT`), and the caller must have compared that
/// handle's identity with the plan. `destination_directory` must be the
/// directory itself, not a link or a junction. The name is resolved against
/// that handle. There is no path fallback.
///
/// An existing destination name is left untouched: `ReplaceIfExists` is 0.
/// A different volume is refused and the source stays where it is.
///
/// The name is one path component. Separators, `.`, `..`, a trailing dot or
/// space, and an empty name are rejected before the system call.
pub fn rename_opened_no_replace(
    source: &File,
    destination_directory: &File,
    new_name: &OsStr,
) -> io::Result<()> {
    let wide = wide_name(new_name)?;
    let name_bytes = wide
        .len()
        .checked_mul(2)
        .ok_or_else(|| io::Error::other("rename name is too long"))?;
    // Microsoft: the buffer is at least the struct plus the name in bytes.
    // The struct already contains one leading UTF-16 unit, so this is larger
    // than the name alone and the extra bytes stay zero.
    let size = size_of::<FILE_RENAME_INFORMATION>()
        .checked_add(name_bytes)
        .ok_or_else(|| io::Error::other("rename name is too long"))?;
    let size_u32 = u32::try_from(size).map_err(|_| io::Error::other("rename name is too long"))?;
    let name_bytes_u32 =
        u32::try_from(name_bytes).map_err(|_| io::Error::other("rename name is too long"))?;
    let name_offset = offset_of!(FILE_RENAME_INFORMATION, FileName);
    if name_offset
        .checked_add(name_bytes)
        .is_none_or(|end| end > size)
    {
        return Err(io::Error::other("rename name does not fit"));
    }
    let layout = Layout::from_size_align(size, align_of::<FILE_RENAME_INFORMATION>())
        .map_err(|_| io::Error::other("rename buffer is not aligned"))?;
    let source_handle = source.as_raw_handle() as HANDLE;
    let directory_handle = destination_directory.as_raw_handle() as HANDLE;

    // SAFETY: `layout` describes a buffer at least as large as
    // FILE_RENAME_INFORMATION plus the wide name in bytes, aligned for that
    // struct. The buffer is allocated here, written, passed to the call, and
    // freed before this block ends, so nothing keeps a pointer to it.
    // `FileNameLength` is the name size in bytes. `ReplaceIfExists` is 0, so
    // a name that already exists is not overwritten. `RootDirectory` is the
    // destination directory handle and `FileName` is one relative component,
    // which is the combination NtSetInformationFile accepts. `io_status`
    // lives on this stack for the whole call. Both file handles belong to the
    // borrowed `File` values, which the caller keeps alive, and this function
    // does not close them. The returned NTSTATUS is converted here. A failed
    // call does not fall back to a path rename.
    unsafe {
        let buffer = alloc(layout);
        if buffer.is_null() {
            return Err(io::Error::other("out of memory"));
        }
        ptr::write_bytes(buffer, 0, size);
        let info = buffer.cast::<FILE_RENAME_INFORMATION>();
        (*info).Anonymous.ReplaceIfExists = 0;
        (*info).RootDirectory = directory_handle;
        (*info).FileNameLength = name_bytes_u32;
        let name_dst = ptr::addr_of_mut!((*info).FileName).cast::<u16>();
        ptr::copy_nonoverlapping(wide.as_ptr(), name_dst, wide.len());
        let mut io_status = IO_STATUS_BLOCK {
            Anonymous: IO_STATUS_BLOCK_0 { Status: 0 },
            Information: 0,
        };
        let status = NtSetInformationFile(
            source_handle,
            &mut io_status,
            buffer.cast(),
            size_u32,
            FileRenameInformation,
        );
        let error = if status == STATUS_SUCCESS {
            None
        } else {
            let dos = RtlNtStatusToDosError(status);
            let readable = match i32::try_from(dos) {
                Ok(code) => io::Error::from_raw_os_error(code),
                Err(_) => io::Error::other("status has no Win32 code"),
            };
            let text = format!("NTSTATUS 0x{:08X}: {readable}", status as u32);
            Some(match status {
                STATUS_OBJECT_NAME_COLLISION => io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("destination exists ({text})"),
                ),
                STATUS_NOT_SAME_DEVICE => io::Error::other(format!("different volume ({text})")),
                _ => io::Error::other(text),
            })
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
