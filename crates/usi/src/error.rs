use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! codes { ($($name:ident = $n:literal, $text:literal;)*) => {
    /// Error codes. Numbers match WASI Preview 1.
    #[allow(clippy::upper_case_acronyms)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Code { $($name = $n,)* }
    impl Code { pub fn text(self) -> &'static str { match self { $(Code::$name => $text,)* } } pub fn from_number(n: u64) -> Option<Code> { match n { $($n => Some(Code::$name),)* _ => None } } }
} }
codes! {
    E2BIG = 1, "argument list too long";     EACCES = 2, "permission denied"; EAGAIN = 6, "try again"; EBADF = 8, "bad file descriptor"; EBUSY = 10, "resource busy";
    ECHILD = 12, "no such child process"; EEXIST = 20, "already exists"; EFAULT = 21, "bad address"; EFBIG = 22, "file too large";
    EINTR = 27, "interrupted"; EINVAL = 28, "invalid argument"; EIO = 29, "input/output error"; EISDIR = 31, "is a directory";
    ELOOP = 32, "too many levels of links"; EMFILE = 33, "too many open files"; ENAMETOOLONG = 37, "name too long"; ENOENT = 44, "no such file or directory";
    ENOEXEC = 45, "cannot execute"; ENOMEM = 48, "out of memory"; ENOSPC = 51, "storage is full"; ENOSYS = 52, "not implemented";
    ENOTDIR = 54, "not a directory"; ENOTEMPTY = 55, "directory not empty"; ENOTSOCK = 57, "not a socket"; ENOTSUP = 58, "not supported"; ENOTTY = 59, "not a terminal";
    EPERM = 63, "operation not permitted"; EPIPE = 64, "broken pipe"; ERANGE = 68, "result too large"; ESPIPE = 70, "illegal seek"; ESRCH = 71, "no such process";
    EADDRINUSE = 3, "address in use"; ECONNREFUSED = 14, "connection refused"; ECONNRESET = 15, "connection reset"; EHOSTUNREACH = 23, "no route to the host"; ENETUNREACH = 40, "network is unreachable"; ETIMEDOUT = 73, "timed out"; EISCONN = 30, "already connected"; ENOTCONN = 53, "not connected";
    EXDEV = 75, "on another file system"; ENOTCAPABLE = 76, "outside the granted directory"; ECANCELED = 11, "cancelled"; ENXIO = 60, "no such device"; EDESTADDRREQ = 17, "destination address required"; EMSGSIZE = 35, "message too long"; EPROTOTYPE = 67, "a socket of another kind"; EINPROGRESS = 26, "in progress"; EALREADY = 7, "already in progress";
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error { pub code: Code, pub detail: String }
pub type Result<T, E = Error> = std::result::Result<T, E>;
impl Error { pub fn new(code: Code, detail: impl Into<String>) -> Self { Error { code, detail: detail.into() } } }
impl From<Code> for Error { fn from(code: Code) -> Self { Error::new(code, "") } }
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { if self.detail.is_empty() { f.write_str(self.code.text()) } else { write!(f, "{}: {}", self.code.text(), self.detail) } }
}
impl fmt::Debug for Error { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "{:?}({})", self.code, self.detail) } }
impl std::error::Error for Error {}
