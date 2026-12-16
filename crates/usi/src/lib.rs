//! URE System Interface: every call a process can make, and the error codes it can get back.
//! Messages are encoded with postcard, so any change to these types must bump `VERSION`. New variants go at the end: programs
//! built for an older minor version then keep working.

mod abi;
mod error;
pub use abi::EVENT_SIZE;
pub use error::{Code, Error, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const VERSION: (u16, u16) = (0, 2);
/// Largest payload of one read or write.
pub const MAX_IO: usize = 1 << 20;
/// Largest width and height of a window's picture.
pub const MAX_WINDOW: u32 = 8192;

pub type Fd = u32;
pub type Pid = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind { File, Dir }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FdKind { File, Dir, Pipe, Tty, Null, Window }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stat { pub kind: NodeKind, pub size: u64, pub mtime_ms: f64, pub ino: u64 }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry { pub name: String, pub kind: NodeKind, pub ino: u64 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FdInfo {
    pub kind: FdKind, pub size: u64, pub mtime_ms: f64, pub ino: u64,
    pub flags: FdFlags,
    /// WASI rights. Stored for the adapter; the kernel itself enforces `flags` and grants.
    pub rights: (u64, u64),
    /// Name under which a directory was handed to the program at start.
    pub preopen: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FdFlags { pub read: bool, pub write: bool, pub append: bool, pub nonblock: bool }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFlags {
    pub read: bool, pub write: bool, pub append: bool, pub nonblock: bool,
    pub create: bool, pub exclusive: bool, pub truncate: bool, pub directory: bool,
    pub rights: (u64, u64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Whence { Set, Cur, End }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Want { Read, Write }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Access { ReadOnly, ReadWrite }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant { pub path: String, pub access: Access }
impl Grant {
    pub fn ro(path: &str) -> Self { Grant { path: path.into(), access: Access::ReadOnly } }
    pub fn rw(path: &str) -> Self { Grant { path: path.into(), access: Access::ReadWrite } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal { Int, Term, Kill, Hup, Pipe }
impl Signal {
    pub fn number(self) -> i32 { match self { Signal::Hup => 1, Signal::Int => 2, Signal::Kill => 9, Signal::Pipe => 13, Signal::Term => 15 } }
    pub fn name(self) -> &'static str { match self { Signal::Hup => "HUP", Signal::Int => "INT", Signal::Kill => "KILL", Signal::Pipe => "PIPE", Signal::Term => "TERM" } }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitStatus {
    /// The program's code, or 128 + signal number.
    pub code: i32, pub signal: Option<Signal>,
    /// Why the program crashed, when it did.
    pub error: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcInfo {
    pub pid: Pid, pub ppid: Pid, pub argv: Vec<String>, pub cwd: String,
    /// None while running.
    pub status: Option<ExitStatus>,
    pub started_ms: f64, pub ended_ms: Option<f64>, pub syscalls: u64,
    /// Size of the program's WASM memory at its latest system call.
    pub memory_bytes: u64, pub threads: u32, pub open_fds: u32, pub grants: Vec<Grant>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpawnArgs {
    pub argv: Vec<String>,
    /// None: inherit the parent's.
    pub env: Option<Vec<(String, String)>>,
    pub cwd: Option<String>,
    /// Parent descriptors that become 0, 1 and 2. None: inherit the parent's.
    pub stdio: Option<[Fd; 3]>,
    /// None: inherit. Otherwise every grant must be covered by the parent's own.
    pub grants: Option<Vec<Grant>>,
    /// Directories passed as descriptors 3 onwards: (name seen by the program, path). None: `/` and the working directory.
    pub preopens: Option<Vec<(String, String)>>,
}

/// A path is relative to `dir` when given (and may not leave it), otherwise to the working directory.
/// An empty path with `dir` means that descriptor itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct At { pub dir: Option<Fd>, pub path: String }
impl From<&str> for At { fn from(p: &str) -> Self { At { dir: None, path: p.into() } } }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Req {
    Version,
    Open { at: At, flags: OpenFlags },
    Close { fd: Fd },
    Read { fd: Fd, len: u32, at: Option<u64> },
    Write { fd: Fd, #[serde(with = "serde_bytes")] data: Vec<u8>, at: Option<u64> },
    Seek { fd: Fd, offset: i64, whence: Whence },
    FdInfo { fd: Fd },
    SetFdFlags { fd: Fd, append: bool, nonblock: bool },
    SetRights { fd: Fd, rights: (u64, u64) },
    Truncate { fd: Fd, size: u64 },
    /// One file, or everything when None. Returns once the data is in the user's folder.
    Sync { fd: Option<Fd> },
    Renumber { from: Fd, to: Fd },
    Poll { subs: Vec<(Fd, Want)>, timeout_ms: Option<f64> },
    Stat { at: At },
    Readdir { fd: Fd },
    Mkdir { at: At },
    Rmdir { at: At },
    Unlink { at: At },
    Rename { from: At, to: At },
    SetTime { at: At, mtime_ms: f64 },
    Chdir { path: String },
    Getcwd,
    Pipe,
    Spawn(SpawnArgs),
    Wait { pid: Pid },
    Kill { pid: Pid, signal: Signal },
    Ps,
    Exit { code: i32, error: Option<String> },
    TtySize { fd: Fd },
    TtyRaw { fd: Fd, raw: bool },
    /// Processes that Ctrl-C on this terminal interrupts. Returns how often it has been pressed.
    TtyForeground { fd: Fd, pids: Vec<Pid> },
    /// Multithreaded build only: runs `wasi_thread_start(tid, arg)` in a new worker of this process.
    ThreadSpawn { arg: i32 },
    ThreadDone,
    /// Opens a window and returns its descriptor. Sizes are in the desktop's units; the first event says what it became.
    WindowOpen { title: String, width: u32, height: u32 },
    WindowTitle { fd: Fd, title: String },
    /// Shows a picture, stretched to the window. Its RGBA pixels travel beside the message, so only the `present` import can send this.
    WindowPresent { fd: Fd, width: u32, height: u32 },
    /// The next event, if one is waiting. `Poll` waits for events.
    WindowEvent { fd: Fd },
    Getpid,
    /// Like `Read`, but stops after a line end.
    ReadLine { fd: Fd, len: u32 },
    /// Another descriptor for the same thing: the lowest free one, or `to`, which is closed first.
    Dup { fd: Fd, to: Option<Fd> },
    /// The first of these children that has ended. Without `block`, None when there is none yet.
    WaitAny { pids: Vec<Pid>, block: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerAction { Move, Down, Up, Leave }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowEvent {
    /// The user wants the window closed. The program decides.
    Close,
    /// Also the first event of every window. `scale` is the number of screen pixels per unit, in percent.
    Resize { width: u32, height: u32, scale: u32 },
    Focus(bool),
    /// `key` is the place on the keyboard as a USB HID usage; `symbol` the character it has in the user's layout, or 0.
    Key { down: bool, repeat: bool, key: u32, symbol: u32, modifiers: u32 },
    /// Typed text, after dead keys and input methods.
    Text(String),
    /// Buttons: 0 left, 1 middle, 2 right. `buttons` has bit n set while button n is down.
    Pointer { action: PointerAction, x: i32, y: i32, button: u32, buttons: u32, modifiers: u32 },
    Wheel { x: i32, y: i32, dx: i32, dy: i32, modifiers: u32 },
}
pub const MOD_SHIFT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_ALT: u32 = 4;
pub const MOD_META: u32 = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Val {
    Unit,
    Num(u64),
    Data(#[serde(with = "serde_bytes")] Vec<u8>),
    Text(String),
    Version(u16, u16),
    Fds(Fd, Fd),
    FdInfo(FdInfo),
    Stat(Stat),
    Entries(Vec<DirEntry>),
    Ready(Vec<u32>),
    Status(ExitStatus),
    Procs(Vec<ProcInfo>),
    Size { cols: u16, rows: u16 },
    WindowEvent(Option<WindowEvent>),
    Child(Option<(Pid, ExitStatus)>),
}
pub type Reply = Result<Val>;

/// Values the kernel hands to a new process worker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcessInit { pub pid: Pid, pub argv: Vec<String>, pub env: Vec<(String, String)>, pub thread: Option<(u32, i32)>, pub shared_memory: Option<(u32, u32)> }

/// WASI right bits that the kernel acts on when a program gives them up.
pub const RIGHT_READ: u64 = 1 << 1;
pub const RIGHT_WRITE: u64 = 1 << 6;

/// Shared-memory replies: an i32 state (0 waiting, 1 chunk ready, 2 this process is over), an i32 total length, then up to this many bytes.
pub const SHARED_HEADER: u32 = 8;
pub const SHARED_CHUNK: u32 = (MAX_IO + (64 << 10)) as u32;

pub fn encode<T: Serialize>(v: &T) -> Vec<u8> { postcard::to_stdvec(v).expect("USI types always encode") }
pub fn decode<T: DeserializeOwned>(b: &[u8]) -> Result<T> { postcard::from_bytes(b).map_err(|_| Error::new(Code::EINVAL, "malformed message")) }

macro_rules! accessors { ($($name:ident: $variant:ident($v:ident) -> $t:ty;)*) => { impl Val { $(pub fn $name(self) -> Result<$t> { match self { Val::$variant($v) => Ok($v), _ => Err(Error::new(Code::EIO, "unexpected reply")) } })* } } }
accessors! { num: Num(v) -> u64; data: Data(v) -> Vec<u8>; text: Text(v) -> String; fd_info: FdInfo(v) -> FdInfo; stat: Stat(v) -> Stat; entries: Entries(v) -> Vec<DirEntry>; ready: Ready(v) -> Vec<u32>; status: Status(v) -> ExitStatus; procs: Procs(v) -> Vec<ProcInfo>; window_event: WindowEvent(v) -> Option<WindowEvent>; child: Child(v) -> Option<(Pid, ExitStatus)>; }
