// Replaces src/wasm.rs of the filetime crate in coreutils: there every function panics with "not implemented", so cp -p
// and cp -a ended in a panic. On WASI, std knows the times of files, and lib.rs sets them through std.
use crate::FileTime;
use std::fs;
use std::io;
use std::path::Path;

pub fn set_symlink_file_times(_p: &Path, _atime: FileTime, _mtime: FileTime) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

pub fn from_last_modification_time(meta: &fs::Metadata) -> FileTime {
    meta.modified().map_or(FileTime::zero(), FileTime::from_system_time)
}

pub fn from_last_access_time(meta: &fs::Metadata) -> FileTime {
    meta.accessed().map_or(FileTime::zero(), FileTime::from_system_time)
}

pub fn from_creation_time(meta: &fs::Metadata) -> Option<FileTime> {
    meta.created().ok().map(FileTime::from_system_time)
}

pub fn open(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}
