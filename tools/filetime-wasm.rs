// Replaces src/wasm.rs of the filetime crate in coreutils: there every function panics with "not implemented", so cp -p
// and cp -a ended in a panic. On WASI, std knows the times of files, but none before 1970: it sees those as far in the future, and
// refuses to set them.
use crate::FileTime;
use std::fs;
use std::io;
use std::path::Path;

unsafe extern "C" { /** tools/modes.c */ fn ure_set_times(path: *const std::ffi::c_char, read_ns: i64, changed_ns: i64, follow: i32) -> i32; }

pub fn set_symlink_file_times(p: &Path, atime: FileTime, mtime: FileTime) -> io::Result<()> { set(p, atime, mtime, false) }
/// lib.rs calls this (crates/xtask/src/image.rs).
pub fn set_file_times(p: &Path, atime: FileTime, mtime: FileTime) -> io::Result<()> { set(p, atime, mtime, true) }
fn set(p: &Path, atime: FileTime, mtime: FileTime, follow: bool) -> io::Result<()> {
    let path = std::ffi::CString::new(p.as_os_str().as_encoded_bytes())?;
    let ns = |t: FileTime| t.unix_seconds().saturating_mul(1_000_000_000).saturating_add(t.nanoseconds() as i64);
    if unsafe { ure_set_times(path.as_ptr(), ns(atime), ns(mtime), follow as i32) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn right(t: std::time::SystemTime) -> FileTime {
    let ns = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()) as u64 as i64;
    FileTime::from_unix_time(ns.div_euclid(1_000_000_000), ns.rem_euclid(1_000_000_000) as u32)
}

pub fn from_last_modification_time(meta: &fs::Metadata) -> FileTime {
    meta.modified().map_or(FileTime::zero(), right)
}

pub fn from_last_access_time(meta: &fs::Metadata) -> FileTime {
    meta.accessed().map_or(FileTime::zero(), right)
}

pub fn from_creation_time(meta: &fs::Metadata) -> Option<FileTime> {
    meta.created().ok().map(right)
}

pub fn open(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}
