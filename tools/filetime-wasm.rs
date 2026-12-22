// Replaces src/wasm.rs of the filetime crate in coreutils: there every function panics with "not implemented", so cp -p
// and cp -a ended in a panic. On WASI, std knows the times of files, and lib.rs sets them through std.
use crate::FileTime;
use std::fs;
use std::io;
use std::path::Path;

/// wasi-libc's.
#[repr(C)]
struct Timespec { seconds: i64, nanoseconds: i32 }
unsafe extern "C" { fn utimensat(dir: i32, path: *const std::ffi::c_char, times: *const Timespec, flags: i32) -> i32; }
const AT_FDCWD: i32 = -2;
const AT_SYMLINK_NOFOLLOW: i32 = 1;

pub fn set_symlink_file_times(p: &Path, atime: FileTime, mtime: FileTime) -> io::Result<()> {
    let path = std::ffi::CString::new(p.as_os_str().as_encoded_bytes())?;
    let times = [atime, mtime].map(|t| Timespec { seconds: t.unix_seconds(), nanoseconds: t.nanoseconds() as i32 });
    if unsafe { utimensat(AT_FDCWD, path.as_ptr(), times.as_ptr(), AT_SYMLINK_NOFOLLOW) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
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
