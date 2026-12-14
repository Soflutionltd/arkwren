use std::alloc::{Layout, alloc, dealloc};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::mem::{align_of, offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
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
                STATUS_NOT_SAME_DEVICE => io::Error::new(
                    io::ErrorKind::CrossesDevices,
                    format!("different volume ({text})"),
                ),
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

macro_rules! read_access_entries {
    ($path:expr, $entries:expr) => {{
        use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
        use windows_sys::Win32::Security::{
            ACL, DACL_SECURITY_INFORMATION, GetAce, GetFileSecurityW, GetSecurityDescriptorDacl,
        };
        let entries: &mut Vec<Vec<u8>> = $entries;
        let mut needed = 0u32;
        let first = GetFileSecurityW(
            $path,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
        if first == 0 && GetLastError() != ERROR_INSUFFICIENT_BUFFER {
            let code = GetLastError();
            Err(io::Error::from_raw_os_error(
                i32::try_from(code).unwrap_or(0),
            ))
        } else if needed == 0 {
            Ok(None)
        } else {
            let mut buffer = vec![0u8; usize::try_from(needed).unwrap_or(0)];
            if buffer.is_empty() {
                Err(io::Error::other("security descriptor size is empty"))
            } else {
                let written = GetFileSecurityW(
                    $path,
                    DACL_SECURITY_INFORMATION,
                    buffer.as_mut_ptr().cast(),
                    needed,
                    &mut needed,
                );
                if written == 0 {
                    let code = GetLastError();
                    Err(io::Error::from_raw_os_error(
                        i32::try_from(code).unwrap_or(0),
                    ))
                } else {
                    let mut present = 0i32;
                    let mut dacl: *mut ACL = std::ptr::null_mut();
                    let mut defaulted = 0i32;
                    if GetSecurityDescriptorDacl(
                        buffer.as_mut_ptr().cast(),
                        &mut present,
                        &mut dacl,
                        &mut defaulted,
                    ) == 0
                    {
                        let code = GetLastError();
                        Err(io::Error::from_raw_os_error(
                            i32::try_from(code).unwrap_or(0),
                        ))
                    } else if present == 0 {
                        Ok(None)
                    } else if dacl.is_null() {
                        Ok(Some("acl"))
                    } else {
                        let count = (*dacl).AceCount;
                        if u32::from(count) > 4096 {
                            Err(io::Error::other("access list is unexpectedly large"))
                        } else {
                            let mut failed = None;
                            for index in 0..u32::from(count) {
                                let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
                                if GetAce(dacl.cast(), index, &mut ace) == 0 || ace.is_null() {
                                    let code = GetLastError();
                                    failed = Some(io::Error::from_raw_os_error(
                                        i32::try_from(code).unwrap_or(0),
                                    ));
                                    break;
                                }
                                let size = usize::try_from(
                                    (*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>())
                                        .AceSize,
                                )
                                .unwrap_or(0);
                                let start = ace as usize;
                                let base = dacl as usize;
                                let list = usize::try_from((*dacl).AclSize).unwrap_or(0);
                                if start < base
                                    || size < 4
                                    || start - base > list
                                    || size > list - (start - base)
                                {
                                    failed =
                                        Some(io::Error::other("access entry is outside the list"));
                                    break;
                                }
                                let bytes = std::slice::from_raw_parts(ace.cast::<u8>(), size);
                                entries.push(bytes.to_vec());
                            }
                            match failed {
                                Some(error) => Err(error),
                                None => Ok(None),
                            }
                        }
                    }
                }
            }
        }
    }};
}

/// Why a cross-volume copy would not be a faithful copy.
///
/// `None` means the file has only the default stream and the same access
/// list as `sibling`, a file or directory just created beside it. A named
/// stream, or an access list that differs from that new sibling, is not
/// reproduced by a byte copy, so the caller keeps the original.
pub fn copy_refusal(path: &Path, sibling: &Path) -> io::Result<Option<&'static str>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        ERROR_HANDLE_EOF, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES,
        ERROR_NOT_SUPPORTED, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        WIN32_FIND_STREAM_DATA,
    };

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut sibling_wide: Vec<u16> = sibling.as_os_str().encode_wide().collect();
    sibling_wide.push(0);
    let mut file_entries = Vec::new();
    let mut sibling_entries = Vec::new();

    // SAFETY: `wide` is a null-terminated path owned by this function.
    // FindFirstStreamW writes one WIN32_FIND_STREAM_DATA that we own. The
    // returned find handle is closed before this block returns, including
    // when a named stream is found. Stream names are read only up to the
    // first zero inside the fixed 296-unit array.
    // GetFileSecurityW is called once to learn the buffer size, then once
    // into a buffer of that size. GetSecurityDescriptorDacl and GetAce only
    // read that buffer. The access entries are not freed separately.
    unsafe {
        let mut data = WIN32_FIND_STREAM_DATA {
            StreamSize: 0,
            cStreamName: [0; 296],
        };
        let handle = FindFirstStreamW(
            wide.as_ptr(),
            FindStreamInfoStandard,
            (&mut data as *mut WIN32_FIND_STREAM_DATA).cast(),
            0,
        );
        if handle == INVALID_HANDLE_VALUE {
            let code = GetLastError();
            if code != ERROR_INVALID_FUNCTION
                && code != ERROR_INVALID_PARAMETER
                && code != ERROR_NOT_SUPPORTED
            {
                return Err(io::Error::from_raw_os_error(
                    i32::try_from(code).unwrap_or(0),
                ));
            }
        } else {
            loop {
                let name = stream_name(&data.cStreamName);
                if !default_stream(&name) {
                    FindClose(handle);
                    return Ok(Some("alternate-stream"));
                }
                data = WIN32_FIND_STREAM_DATA {
                    StreamSize: 0,
                    cStreamName: [0; 296],
                };
                if FindNextStreamW(handle, (&mut data as *mut WIN32_FIND_STREAM_DATA).cast()) == 0 {
                    let code = GetLastError();
                    FindClose(handle);
                    if code != ERROR_HANDLE_EOF && code != ERROR_NO_MORE_FILES {
                        return Err(io::Error::from_raw_os_error(
                            i32::try_from(code).unwrap_or(0),
                        ));
                    }
                    break;
                }
            }
        }

        if let Some(reason) = read_access_entries!(wide.as_ptr(), &mut file_entries)? {
            return Ok(Some(reason));
        }
        if let Some(reason) = read_access_entries!(sibling_wide.as_ptr(), &mut sibling_entries)? {
            return Ok(Some(reason));
        }
        file_entries.sort();
        sibling_entries.sort();
        if file_entries != sibling_entries {
            return Ok(Some("acl"));
        }
        Ok(None)
    }
}

fn stream_name(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn default_stream(name: &str) -> bool {
    matches!(
        name,
        "::$DATA" | ":$I30:$INDEX_ALLOCATION" | "::$INDEX_ALLOCATION"
    )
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

/// Leave only the current user on the access list of `path`, and stop
/// inheriting entries from the parent.
///
/// A directory gets full control, inherited by the files and folders it will
/// contain. A file gets read and write (which include synchronize and reading
/// its own access list). The call does not depend on the environment and
/// starts no other program.
pub fn restrict_to_current_user(path: &Path, directory: bool) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INSUFFICIENT_BUFFER, GetLastError, HLOCAL, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        EXPLICIT_ACCESS_W, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, SET_ACCESS, SetEntriesInAclW,
        SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetTokenInformation, NO_INHERITANCE,
        PROTECTED_DACL_SECURITY_INFORMATION, SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY,
        TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ALL_ACCESS, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let os_error = |code: u32| io::Error::from_raw_os_error(i32::try_from(code).unwrap_or(0));
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path holds a zero",
        ));
    }
    wide.push(0);
    let (rights, inheritance) = if directory {
        (FILE_ALL_ACCESS, SUB_CONTAINERS_AND_OBJECTS_INHERIT)
    } else {
        (FILE_GENERIC_READ | FILE_GENERIC_WRITE, NO_INHERITANCE)
    };

    // SAFETY: OpenProcessToken writes one handle we own; it is closed before
    // any return below. GetTokenInformation is called once to learn the size,
    // then into a buffer of u64 words (aligned for TOKEN_USER) at least that
    // large; the SID it points to lives inside that buffer, which outlives
    // every use of the SID. SetEntriesInAclW reads one EXPLICIT_ACCESS_W that
    // lives on this stack and writes one ACL pointer, freed with LocalFree
    // after SetNamedSecurityInfoW, on success and on failure. `wide` is a
    // null-terminated path owned by this function.
    unsafe {
        let mut token: HANDLE = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut needed = 0u32;
        GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut needed);
        let first = GetLastError();
        if first != ERROR_INSUFFICIENT_BUFFER || needed == 0 {
            CloseHandle(token);
            return Err(os_error(first));
        }
        let words = (needed as usize).div_ceil(size_of::<u64>());
        let mut buffer = vec![0u64; words];
        let read = GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            needed,
            &mut needed,
        );
        let read_error = GetLastError();
        CloseHandle(token);
        if read == 0 {
            return Err(os_error(read_error));
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();

        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: rights,
            grfAccessMode: SET_ACCESS,
            grfInheritance: inheritance,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: ptr::null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: user.User.Sid.cast(),
            },
        };
        let mut acl: *mut ACL = ptr::null_mut();
        let built = SetEntriesInAclW(1, &entry, ptr::null(), &mut acl);
        if built != 0 {
            return Err(os_error(built));
        }
        let applied = SetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            acl,
            ptr::null(),
        );
        LocalFree(acl as HLOCAL);
        if applied != 0 {
            return Err(os_error(applied));
        }
        Ok(())
    }
}
