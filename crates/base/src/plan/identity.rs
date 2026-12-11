#[cfg(unix)]
use std::fs;
#[cfg(windows)]
use std::fs::File;
use std::io;
use std::path::Path;

use crate::plan::model::FileIdentity;

pub(crate) fn file_identity(path: &Path) -> io::Result<FileIdentity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path)?;
        Ok(FileIdentity {
            device: meta.dev(),
            index: meta.ino(),
        })
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Microsoft `CreateFileW`: do not follow a reparse point, and allow
        // opening a directory. Both flags are passed through the safe
        // `OpenOptionsExt::custom_flags`. The identity itself comes from
        // `winapi-util`, whose public function is safe to call.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let handle = winapi_util::Handle::from_file(file);
        let info = winapi_util::file::information(&handle)?;
        Ok(FileIdentity {
            device: info.volume_serial_number(),
            index: info.file_index(),
        })
    }
}
