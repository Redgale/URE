//! URE System Interface: every call a process can make, and the error codes it can get back.
//! Messages are encoded with postcard, so any change to these types must bump `VERSION`. New variants go at the end: programs
//! built for an older minor version then keep working.

mod abi;
mod error;
pub mod module;
mod text;
pub use abi::EVENT_SIZE;
pub use error::{Code, Error, Result};
pub use text::{bytes_of, text_of};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Added to an index in `Val::Ready`.
pub const GONE: u32 = 1 << 31;
/// The same for sockets: the connection failed, the other end sends nothing more, and nothing goes either way.
pub const FAILED: u32 = 1 << 30;
pub const SILENT: u32 = 1 << 29;
pub const CUT: u32 = 1 << 28;
/// The number in an answer of `Poll`, without those.
pub const READY: u32 = CUT - 1;

pub const VERSION: (u16, u16) = (0, 6);
/// Largest payload of one read or write.
pub const MAX_IO: usize = 1 << 20;
/// Largest width and height of a window's picture.
pub const MAX_WINDOW: u32 = 8192;

pub type Fd = u32;
pub type Pid = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind { File, Dir, /** Like `/dev/null`: there is nothing to keep. */ Device, /** A symbolic link itself, not what it leads to. */ Link, /** With a name, by `mkfifo`. */ Pipe, /** The place of a socket. */ Socket }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FdKind { File, Dir, Pipe, Tty, Null, Window, Socket, Event, Sound, Datagram, /** `Req::Watcher`; the size says how many bytes wait. */ Watcher, /** A connection that keeps messages apart. */ Packets, /** A symbolic link itself, opened only as a place. */ Link }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stat { pub kind: NodeKind, pub size: u64, pub mtime_ms: f64, /** When it was read, if somebody said so, or else changed. */ pub atime_ms: f64, pub ino: u64, /** Who may do what (Linux's 12 bits), if somebody has set it. */ pub mode: Option<u16>, /** How many names a file has. */ pub links: u32 }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry { pub name: String, pub kind: NodeKind, pub ino: u64 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FdInfo {
    pub kind: FdKind, pub size: u64, pub mtime_ms: f64, pub atime_ms: f64, pub ino: u64,
    pub flags: FdFlags,
    /// WASI rights. Stored for the adapter; the kernel itself enforces `flags` and grants.
    pub rights: (u64, u64),
    /// Name under which a directory was handed to the program at start.
    pub preopen: Option<String>,
    /// As in `Stat`.
    pub mode: Option<u16>, pub links: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FdFlags { pub read: bool, pub write: bool, pub append: bool, pub nonblock: bool }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFlags {
    pub read: bool, pub write: bool, pub append: bool, pub nonblock: bool,
    pub create: bool, pub exclusive: bool, pub truncate: bool, pub directory: bool,
    pub rights: (u64, u64),
    /// Of a file that this makes, before the process's `Umask` is taken away. None: 666.
    pub mode: Option<u16>,
    /// The program has one thread for all that it does: it asks again (`EAGAIN`) instead of waiting for the other end of a pipe with a name.
    pub asks: bool,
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

macro_rules! signals { ($($id:ident = $n:literal $name:literal;)*) => {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Signal { $($id),* }
    impl Signal {
        /// As on Linux.
        pub const fn number(self) -> i32 { match self { $(Signal::$id => $n),* } }
        pub fn name(self) -> &'static str { match self { $(Signal::$id => $name),* } }
        pub fn from_number(n: u32) -> Option<Signal> { match n { $($n => Some(Signal::$id),)* _ => None } }
        /// The signal's place in a mask.
        pub const fn bit(self) -> u64 { 1 << (self.number() - 1) }
    }
} }
signals! {
    Int = 2 "INT"; Term = 15 "TERM"; Kill = 9 "KILL"; Hup = 1 "HUP"; Pipe = 13 "PIPE"; Quit = 3 "QUIT"; Ill = 4 "ILL"; Trap = 5 "TRAP"; Abrt = 6 "ABRT"; Bus = 7 "BUS"; Fpe = 8 "FPE"; Usr1 = 10 "USR1";
    Segv = 11 "SEGV"; Usr2 = 12 "USR2"; Alrm = 14 "ALRM"; Stkflt = 16 "STKFLT"; Chld = 17 "CHLD"; Cont = 18 "CONT"; Stop = 19 "STOP"; Tstp = 20 "TSTP"; Ttin = 21 "TTIN"; Ttou = 22 "TTOU"; Urg = 23 "URG";
    Xcpu = 24 "XCPU"; Xfsz = 25 "XFSZ"; Vtalrm = 26 "VTALRM"; Prof = 27 "PROF"; Winch = 28 "WINCH"; Io = 29 "IO"; Pwr = 30 "PWR"; Sys = 31 "SYS";
}
/// What happened to a child since its parent last asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change { Exited(ExitStatus), Stopped(Signal), Continued }
/// The children a parent waits for. Group 0 is the parent's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Who { Any, Pid(Pid), Group(Pid) }
/// How a terminal treats what is typed and printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TtyMode {
    pub echo: bool, /** Whole lines, which can be edited. */ pub canonical: bool, /** Ctrl-C, Ctrl-Z and Ctrl-\ send signals. */ pub signals: bool, pub cr_to_nl: bool, /** Line ends are printed as CR LF. */ pub nl_to_crnl: bool,
    /// Without `canonical`: a read waits for at least this many bytes (only 0 and 1 differ), and for this many tenths of a second when that is 0.
    pub min: u8, pub time: u8,
    /// The rest of what `tcsetattr` was given, for `tcgetattr`: the four words of flags, and the keys, by Linux's numbers. 0 is no key.
    pub flags: [u32; 4], pub keys: [u8; 19],
}
/// What programs ask of a terminal apart from its mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TtyAsk {
    /// It becomes the caller's own: that of its session, which has none.
    Take,
    /// The caller has none any more.
    Leave,
    /// Whose it is: the number of the session.
    Session,
    /// Of a pseudo-terminal's end for the screen: the number of the other end, whether nobody may open that yet, and a new descriptor for it.
    Number, Locked(Option<bool>), Other,
    /// Forgets what was typed, or printed, and not read.
    Flush { typed: bool, printed: bool },
    Resize { cols: u16, rows: u16 },
    /// How many bytes can be read.
    Waiting,
}
impl TtyMode {
    const FLAGS: [u32; 4] = [0x4100, 5, 0xbf, 0x8a3b];
    /// Ctrl-C, Ctrl-\, the delete key, Ctrl-U, Ctrl-D and so on.
    const KEYS: [u8; 19] = [3, 28, 127, 21, 4, 0, 1, 0, 17, 19, 26, 0, 18, 15, 23, 22, 0, 0, 0];
    pub const COOKED: TtyMode = TtyMode { echo: true, canonical: true, signals: true, cr_to_nl: true, nl_to_crnl: true, min: 1, time: 0, flags: Self::FLAGS, keys: Self::KEYS };
    pub const RAW: TtyMode = TtyMode { echo: false, canonical: false, signals: false, cr_to_nl: false, nl_to_crnl: false, min: 1, time: 0, flags: [0x4000, 0, 0xbf, 0x8a30], keys: Self::KEYS };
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

/// What runs in the terminal has the working directory and the environment of the program that asks, if `args` has none, and in any case
/// its grants.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Terminal { pub args: SpawnArgs, pub title: Option<String>, /** The window stays open when the program has ended. */ pub hold: bool }

/// A path is relative to `dir` when given (and may not leave it), otherwise to the working directory.
/// An empty path with `dir` means that descriptor itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// When something was changed, and when it was read. What is None stays. Without `follow`, of a symbolic link itself.
    SetTimes { at: At, mtime_ms: Option<f64>, atime_ms: Option<f64>, follow: bool },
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
    WindowOpen { title: String, width: u32, height: u32, options: WindowOptions },
    /// Changes an open window. Events say what it became.
    WindowSet { fd: Fd, change: WindowSetting },
    /// Asks the user, through the desktop, for files or a folder (ADR 0024). Returns the paths, each followed by a zero byte;
    /// nothing when the user cancels.
    Choose(Choosing),
    WindowTitle { fd: Fd, title: String },
    /// Shows a picture, stretched to the window. Its RGBA pixels travel beside the message, so only the `present` import can send this.
    WindowPresent { fd: Fd, width: u32, height: u32 },
    /// The next event, if one is waiting. `Poll` waits for events.
    WindowEvent { fd: Fd },
    /// Opens a sound, which plays the PCM written to it (ADR 0026). Returns its descriptor.
    SoundOpen { rate: u32, channels: u32, format: SoundFormat },
    SoundControl { fd: Fd, what: SoundControl },
    Getpid,
    /// Like `Read`, but stops after a line end.
    ReadLine { fd: Fd, len: u32 },
    /// Another descriptor for the same thing: the lowest free one, or `to`, which is closed first.
    Dup { fd: Fd, to: Option<Fd> },
    /// The first of these children that has ended. Without `block`, None when there is none yet.
    WaitAny { pids: Vec<Pid>, block: bool },
    /// A second process that continues from the same point, with the same descriptors. Its memory travels beside the message, so only
    /// the `fork` import can send this. `stack` is the stack pointer at that point.
    Fork { stack: u32 },
    /// Runs another program in this process. Never answers when it succeeds.
    Exec { path: String, argv: Vec<String>, env: Vec<(String, String)>, cwd: String },
    CloseOnExec { fd: Fd, to: Option<bool> },
    /// Another descriptor for the same thing: the lowest free one that is not below `least`.
    DupAbove { fd: Fd, least: Fd, cloexec: bool },
    /// Process 0 is the caller. Group 0 is a new one, led by that process. Returns the group.
    Group { pid: Pid, to: Option<Pid> },
    /// Group 0 is the caller's own. Without a signal this only checks that the group exists.
    KillGroup { group: Pid, signal: Option<Signal> },
    /// Masks of the signals (bit n - 1 for signal n) that this process handles, ignores and holds back. Returns those it ignores.
    Signals { set: Option<(u64, u64, u64)> },
    /// Signals that have arrived and that the process handles. They count as handled from now on.
    TakeSignals,
    /// Sends ALRM after this time, instead of any earlier alarm. Returns how many milliseconds that one still had.
    Alarm { ms: Option<f64> },
    /// The same for time that the process computes, counted as VTALRM or as PROF.
    CpuAlarm { signal: Signal, ms: Option<f64> },
    /// Waits for a signal beside other threads of the process, which may compute meanwhile.
    AwaitSignal,
    /// Whether all threads of the process wait for each other or for time to pass, without any other call.
    Idle(bool),
    /// The next change of these children. An ended child is reported once, not counting a `peek`. Without `block`, None when there is nothing new.
    WaitFor { who: Who, block: bool, stopped: bool, continued: bool, peek: bool },
    /// The group that keys like Ctrl-C reach and that may read from the terminal.
    TtyGroup { fd: Fd, to: Option<Pid> },
    Tty { fd: Fd, ask: TtyAsk },
    TtyMode { fd: Fd, to: Option<TtyMode> },
    /// Where an open file or directory is now.
    PathOf { fd: Fd },
    /// How many descriptors this process and those it starts may have. Returns the present limit.
    MaxFds { to: Option<u32> },
    /// Locks a part of a file (`to` true: alone, false: together with others) or unlocks it. A length of 0 reaches to any end.
    /// Without `block`, EAGAIN when someone else is in the way.
    Lock { fd: Fd, kind: LockKind, start: u64, len: u64, to: Option<bool>, block: bool },
    /// The lock that would be in the way.
    LockedBy { fd: Fd, kind: LockKind, start: u64, len: u64, exclusive: bool },
    /// Like `Spawn`, but passes on all descriptors below `closed_from` that `exec` would keep. `fds` then says what some of the
    /// child's descriptors are instead: one of the caller's, or closed.
    SpawnWith { args: SpawnArgs, closed_from: Option<Fd>, fds: Vec<(Fd, Option<Fd>)> },
    /// Two connected sockets.
    SocketPair,
    /// A socket for connections between programs in URE. Nothing here reaches the network.
    /// `unnamed` is what it says its name is until it has one.
    Socket { unnamed: String },
    /// Gives a socket a name: a path, or for an internet address `host:port`, of which only the port counts. Port 0 picks a free one.
    Bind { fd: Fd, name: String },
    Listen { fd: Fd, backlog: u32 },
    Connect { fd: Fd, name: String },
    Accept { fd: Fd },
    /// The name of this end or of the other.
    SocketName { fd: Fd, peer: bool },
    Shutdown { fd: Fd, read: bool, write: bool },
    /// Like `Read`, but the data stays.
    Peek { fd: Fd, len: u32 },
    /// A socket for datagrams between programs in URE, which go whole to the socket of the port they name, or are lost. Their ports
    /// are apart from those of connections. `Bind`, `Connect`, `SocketName`, `Read`, `Write` and `Peek` work on it as well.
    Datagram { unnamed: String },
    /// Sends a datagram to `to`, or to where the socket is connected. On a connection, `to` must be absent.
    SendTo { fd: Fd, to: Option<String>, #[serde(with = "serde_bytes")] data: Vec<u8> },
    /// The next datagram, cut to `len`, and where it came from (`Val::Received`). From a connection, what `Read` would give, from "".
    ReceiveFrom { fd: Fd, len: u32, peek: bool },
    /// A counter that reads of 8 bytes take, all of it or in `semaphore` mode one, and writes of 8 bytes add to (Linux's `eventfd`).
    EventFd { count: u64, semaphore: bool },
    /// A child like that of `Fork`, but without memory or a worker of its own until it runs another program (`vfork`). Its parent
    /// makes its calls for it, with `As`. Returns the child.
    Borrow,
    /// A call of such a child. ESRCH once it has ended or runs another program.
    As { child: Pid, req: Box<Req> },
    /// Signals that have arrived and wait, as a mask.
    SignalsPending,
    /// Who sent the last signal of this kind: a process, or 0 for the kernel.
    SignalSender { signal: Signal },
    /// Takes one of these signals, which the program holds back, and returns its number. EAGAIN when none came in time.
    WaitSignal { set: u64, ms: Option<f64> },
    /// Linux's `epoll`, `timerfd` and `signalfd`: descriptors that tell what happens to others, to time and to signals.
    Epoll,
    EpollControl { fd: Fd, of: Fd, change: EpollChange },
    EpollWait { fd: Fd, most: u32, timeout_ms: Option<f64> },
    Timer { /** Its absolute times count from the start of the system, not from 1970. */ since_start: bool },
    /// Returns what was left and the interval, in ms. A time of 0 turns the timer off.
    TimerSet { fd: Fd, to: Option<TimerSetting> },
    /// Changes `fd`, or makes a new one. Reads give `struct signalfd_siginfo`.
    SignalFd { fd: Option<Fd>, set: u64 },
    /// Like `Write`, but nobody at the other end is only an error, and sends no signal.
    WriteQuietly { fd: Fd, #[serde(with = "serde_bytes")] data: Vec<u8> },
    /// A request that `Interrupt` can end with EINTR while it waits. The process chooses the numbers.
    Keyed { key: u32, req: Box<Req> },
    Interrupt { key: u32 },
    /// What the system knows of itself: `Val::System`.
    System,
    /// How much the browser lets URE store, and how much of it is free, in bytes: `Val::Span`. ENOSYS where it does not tell.
    Space,
    /// How long the caller, and those of its children whose end it has been told, have computed, in ms: `Val::Span`.
    Times,
    /// Where `exe`, `cwd` or `root` of a process in `/proc` leads.
    ProcLink { pid: Pid, name: String },
    /// Why a connection failed or ended, as a WASI number, and 0 for no reason. It is told once.
    SocketError { fd: Fd },
    // Symbolic links. The other requests follow them, except those that make, remove or rename a name.
    /// What is at a path itself.
    LinkStat { at: At },
    /// Makes a link that leads to `target`, which need not be there.
    LinkMake { target: String, at: At },
    /// Where a link leads: `Val::Text`. EINVAL for anything else.
    LinkRead { at: At },
    /// Opens what is at a path, but no link (ELOOP).
    LinkOpen { at: At, flags: OpenFlags },
    /// Like `Open` (or `LinkOpen`, when not to `follow`), for a program that will read. The answer says at once what it would ask next
    /// about a file, and its bytes if there are at most `AHEAD_MAX` (`Val::Opened`).
    OpenAhead { at: At, flags: OpenFlags, follow: bool },
    /// Requests whose answers nobody waits for, and then one whose answer counts.
    After { before: Vec<Req>, req: Box<Req> },
    /// Like `Stat` (or `LinkStat`, when not to `follow`). The answer says too for how long it holds (`Val::Looked`).
    Look { at: At, follow: bool },
    /// A descriptor from which events about files are read, as Linux's `inotify_init` gives.
    Watcher,
    /// Watches a file or folder for events, whose bits are Linux's. Gives the watch's number; for a path that is watched already, the same.
    Watch { fd: Fd, at: At, mask: u32, follow: bool },
    Unwatch { fd: Fd, watch: i32 },
    /// Cuts or lengthens a file without opening it.
    TruncateAt { at: At, size: u64 },
    /// Writes to a socket between programs of this computer, or sends a datagram, and hands over descriptors with it. Writes what fits now,
    /// at least one byte. Without `quiet`, writing to nobody is a signal.
    Pass { fd: Fd, to: Option<String>, #[serde(with = "serde_bytes")] data: Vec<u8>, fds: Vec<Fd>, quiet: bool },
    /// Like `ReceiveFrom`, but takes descriptors that came with the bytes, `most` at most (`Val::Passed`).
    ReceiveWith { fd: Fd, len: u32, most: u32, cloexec: bool },
    /// Whether a socket, once bound, allows others at its port that allow it too.
    Share { fd: Fd, how: Share },
    /// Two connected sockets for datagrams.
    DatagramPair,
    /// A socket for IPv6 that leaves its port to others for IPv4.
    OnlySix { fd: Fd, on: bool },
    /// A limit by Linux's number (`RLIMIT_…`): the present one and the most it may be, after setting them if asked. Those whom this process
    /// starts have the same.
    Limit { /** 0: the caller. */ pid: Pid, what: u32, to: Option<(u64, u64)> },
    /// Says who may do what: Linux's 12 bits.
    Chmod { at: At, mode: u16 },
    /// `Mkdir` and `mkfifo`, with a mode from which the `Umask` is taken away.
    MakeDir { at: At, mode: u16 },
    MakePipe { at: At, mode: u16 },
    /// What new files and folders do not allow. Returns the old one. Those whom this process starts have the same.
    Umask { to: Option<u16> },
    /// Gives the file `from` another name: a hard link.
    Name { from: At, to: At, /** A symbolic link itself is not meant. */ follow: bool },
    /// The place of a socket.
    MakeSocket { at: At, mode: u16 },
    /// Whether closing a socket cuts its connection off (`SO_LINGER` with a time of 0), which the other end sees as ECONNRESET.
    Cuts { fd: Fd, on: bool },
    /// An option of a socket that only its programs ask for: everybody who has the socket sees the same, and those it accepts start with it.
    /// Answers what it is now, nothing if it was never set.
    SocketOption { fd: Fd, level: u32, name: u32, to: Option<Vec<u8>> },
    /// The priority of a process, a group or a user (`which` as in Linux), after setting it if asked: from -20, the first, to 19. It is told
    /// as 20 less that number. Those whom this process starts have the same. It changes nothing: the browser decides who runs when.
    Priority { which: u32, who: Pid, to: Option<i32> },
    /// The processors that a process keeps to, one bit each, after the change if there is one. The browser chooses all the same.
    Processors { pid: Pid, to: Option<Vec<u8>> },
    /// Which signal the caller gets when its parent ends: 0 for none. `to` changes it.
    WhenParentEnds { to: Option<u32> },
    /// The session of a process (0: of the caller), as `getsid`. With `new` the caller begins one, as `setsid`: it leads it and a group in it,
    /// and has no terminal. Who may do something to whom does not depend on this.
    Session { pid: Pid, new: bool },
    /// Asks an open `/dev/dsp` for something, and how it is then: `Val::Dsp`. ENOTTY for anything else.
    Dsp { fd: Fd, ask: DspAsk },
    /// Like `Read` at the descriptor's position, for a program that reads a file from front to back. Of a file, `more` bytes behind it come
    /// along (`Val::Ran`), which do not count as read.
    ReadOn { fd: Fd, len: u32, more: u32 },
    /// The name that the process goes by in lists, at first that of its program (`PR_SET_NAME`). Sets it, if there is one here, and
    /// its arguments, if it has written over them.
    Comm { to: Option<String>, argv: Option<Vec<String>> },
    /// Moves what is there now, up to `len` bytes, from one descriptor to another, one of which must be a pipe (`splice`). What does not
    /// fit stays where it is. The places are for files, whose positions then stay. With `now` it does not wait for the pipe.
    Splice { from: Fd, from_at: Option<u64>, to: Fd, to_at: Option<u64>, len: u32, now: bool },
    /// A socket for connections on this computer that keep messages apart (`SOCK_SEQPACKET`), or two that are connected.
    Packets { pair: bool },
    /// By which of Linux's policies a process gets computing time (`SCHED_…`, with `SCHED_RESET_ON_FORK`), after setting it if asked. It is
    /// remembered and passed on; the browser alone decides who computes.
    Policy { /** 0: the caller. */ pid: Pid, to: Option<(u32, u32)> },
    /// What the kernel should hear at once, though nobody waits for an answer. It gives none.
    Told { what: Vec<Req> },
    /// A program runs in a terminal's window. The answer comes when the window is closed.
    Terminal(Terminal),
}
impl Req {
    /// The paths that it names.
    pub fn places(&self) -> [Option<&At>; 2] {
        use Req::*;
        match self {
            Open { at, .. } | Stat { at } | Mkdir { at } | Rmdir { at } | Unlink { at } | SetTimes { at, .. } | LinkStat { at } | LinkMake { at, .. } | LinkRead { at } | LinkOpen { at, .. } | OpenAhead { at, .. } | Look { at, .. }
                | Watch { at, .. } | TruncateAt { at, .. } | Chmod { at, .. } | MakeDir { at, .. } | MakePipe { at, .. } | MakeSocket { at, .. } => [Some(at), None],
            Rename { from, to } | Name { from, to, .. } => [Some(from), Some(to)],
            _ => [None, None],
        }
    }
}
/// With `Turns`, what comes is spread over the sockets; with `Latest`, the one bound last gets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Share { #[default] Never, Latest, Turns }
/// The release of Linux whose answers URE gives.
pub const LINUX_RELEASE: &str = "6.18.0-ure";
/// What the browser tells about the computer. It rounds the memory.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Machine { pub cores: u32, pub memory: Option<u64>, /** Its name and version. */ pub browser: String }
/// `memory` is what programs may count on; `used` is that of all programs. The loads are averages of 1, 5 and 15 minutes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct System { pub machine: Machine, pub memory: u64, pub used: u64, pub uptime_ms: f64, pub loads: [f64; 3], pub processes: u32 }
/// What `epoll` waits for: Linux's bits, and what the program wants to be told with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interest { pub events: u32, pub data: u64 }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EpollChange { Add(Interest), Modify(Interest), Remove }
pub mod epoll { pub const IN: u32 = 1; pub const OUT: u32 = 4; pub const ERR: u32 = 8; pub const HUP: u32 = 0x10; pub const RDHUP: u32 = 0x2000; pub const ONESHOT: u32 = 1 << 30; pub const EDGE: u32 = 1 << 31; }
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerSetting { pub ms: f64, pub absolute: bool, pub interval_ms: f64 }
/// Whom a lock belongs to: the process, or the open file with all its descriptors. Those of `flock` are a world of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LockKind { Process, File, Flock }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockInfo { pub exclusive: bool, pub start: u64, pub len: u64, pub pid: Pid }
/// Where directories are handed to programs that say they look for them here, to keep the first descriptors free.
pub const PREOPENS: Fd = 1000;

/// What else a new window is (ADR 0023). Positions are those of the inside, from the top left of the desktop's area.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowOptions {
    /// Another window of the process, which this one belongs to and stays above.
    pub owner: Option<Fd>,
    /// No frame, no taskbar button, never the keyboard. Needs an owner, and moves with it.
    pub popup: bool,
    /// The picture's alpha counts; its pixels are straight RGBA.
    pub transparent: bool,
    /// Where it opens. Otherwise the desktop chooses: over the owner, if there is one.
    pub at: Option<(i32, i32)>,
}
/// Interleaved, little-endian samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundFormat { S16, F32 }
impl SoundFormat { pub fn bytes(self) -> u32 { match self { SoundFormat::S16 => 2, SoundFormat::F32 => 4 } } }
pub const SOUND_RATES: std::ops::RangeInclusive<u32> = 8000..=192_000;
pub const MAX_SOUND_CHANNELS: u32 = 8;
/// What programs ask of `/dev/dsp`. A wish that cannot be had gives the nearest that can.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DspAsk { State, Rate(u32), Channels(u32), /** 16 bits with a sign, or else 8 without. */ Wide(bool), /** The buffer: how many parts, and their bytes. */ Parts { count: u32, size: u32 }, Drain, Drop, Pause(bool) }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DspState { pub rate: u32, pub channels: u32, pub wide: bool, /** Bytes in a part of the buffer, and how many parts there are. */ pub part: u32, pub parts: u32, /** Bytes that wait to be heard. */ pub queued: u32, /** Bytes heard since it was opened or last changed. */ pub heard: u64 }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundControl {
    /// How many frames were written and are not yet heard.
    Queued,
    /// Waits until everything written is heard.
    Drain,
    /// Throws away what has not been heard.
    Drop,
    Pause(bool),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowSetting {
    Position { x: i32, y: i32 },
    Size { width: u32, height: u32 },
    /// Whether the user can change its size.
    Resizable(bool),
    /// Until the user presses a pointer button outside the window and its popups, which ends it with `WindowEvent::Outside`.
    Grab(bool),
    /// One of `CURSORS`.
    Cursor(String),
    /// A pointer of the program's own: straight RGBA, at most `POINTER_MOST` wide and high. `x` and `y` say which dot of it points.
    Pointer { width: u32, height: u32, x: u32, y: u32, #[serde(with = "serde_bytes")] pixels: Vec<u8> },
    /// Without URE's title bar, for programs that draw their own.
    Bare(bool),
    /// The user has pressed the pointer in the program's own title bar or at its edge: until the release, the window moves, or
    /// changes its size by the side that -1 (left, top) and 1 (right, bottom) name.
    Drag { x: i32, y: i32 },
    Maximized(bool),
    Minimize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChooseKind { Open, OpenMany, Save, Folder }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choosing {
    pub kind: ChooseKind,
    pub title: String,
    /// Where it starts; empty for the home folder.
    pub folder: String,
    /// The name it suggests when saving.
    pub name: String,
    /// Names and patterns such as `*.java`, which limit the files shown. The first is chosen at the start.
    pub filters: Vec<(String, Vec<String>)>,
    /// The window it belongs to.
    pub owner: Option<Fd>,
}
/// Browsers show no larger ones.
pub const POINTER_MOST: u32 = 128;
/// The pointer's shapes: CSS's keywords.
pub const CURSORS: [&str; 36] = ["default", "none", "context-menu", "help", "pointer", "progress", "wait", "cell", "crosshair", "text", "vertical-text", "alias", "copy", "move", "no-drop", "not-allowed", "grab", "grabbing", "all-scroll", "col-resize", "row-resize", "n-resize", "e-resize", "s-resize", "w-resize", "ne-resize", "nw-resize", "se-resize", "sw-resize", "ew-resize", "ns-resize", "nesw-resize", "nwse-resize", "zoom-in", "zoom-out", "auto"];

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
    /// Buttons: 0 left, 1 middle, 2 right. `buttons` has bit n set while button n is down. `time` is when it happened, in milliseconds
    /// since some moment: a busy program sees events late, and double clicks depend on when the user clicked.
    Pointer { action: PointerAction, x: i32, y: i32, button: u32, buttons: u32, modifiers: u32, time: u32 },
    Wheel { x: i32, y: i32, dx: i32, dy: i32, modifiers: u32 },
    /// Where the inside is now, the desktop's size, and how wide the frame is at the left (and right and bottom) and at the top.
    Move { x: i32, y: i32, desktop_width: u32, desktop_height: u32, left: u32, top: u32 },
    /// The grab has ended: the user pressed a pointer button elsewhere.
    Outside,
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
    /// Which of them are ready. `GONE` is added if the other end of a pipe has gone, and `FAILED`, `SILENT` and `CUT` for sockets.
    Ready(Vec<u32>),
    Status(ExitStatus),
    Procs(Vec<ProcInfo>),
    Size { cols: u16, rows: u16 },
    WindowEvent(Option<WindowEvent>),
    Child(Option<(Pid, ExitStatus)>),
    Change(Option<(Pid, Change)>),
    TtyMode(TtyMode),
    Lock(Option<LockInfo>),
    Received { #[serde(with = "serde_bytes")] data: Vec<u8>, from: String },
    /// Linux's bits, and what the program gave with its interest.
    Events(Vec<(u32, u64)>),
    /// What is left of a time, and its interval.
    Span(f64, f64),
    System(Box<System>),
    /// The new descriptor. For a file also what is known of it, and its bytes unless it is large.
    Opened { fd: Fd, info: Option<FdInfo>, #[serde(with = "serde_bytes")] data: Option<Vec<u8>> },
    /// What is there, or that nothing is, and since which change: it holds, for `Stat` and `LinkStat` alike, as long as that is the
    /// last one. None when that cannot be told, or a link is on the way.
    Looked { found: Result<Stat>, since: Option<Changes> },
    /// `lost`: more descriptors came than were wanted. `by`: who wrote them, if the reader asked for that (0: not known).
    Passed { #[serde(with = "serde_bytes")] data: Vec<u8>, from: String, fds: Vec<Fd>, lost: bool, by: Option<Pid> },
    /// A limit now, and the most it may be.
    Limits(u64, u64),
    Dsp(DspState),
    /// Bytes of a file, and the position behind those that were asked for.
    Ran { #[serde(with = "serde_bytes")] data: Vec<u8>, at: u64 },
}
pub type Reply = Result<Val>;
/// Counts what changes in the file system: names (what is there, and folders' times), and what is in files. Every answer to a program says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes { pub names: u32, pub contents: u32 }
/// The largest file whose bytes come with its descriptor.
pub const AHEAD_MAX: u64 = 128 << 10;

/// Values the kernel hands to a new process worker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcessInit { /** When the system started, by `Date.now`. */ pub booted_ms: f64, pub pid: Pid, pub argv: Vec<String>, pub env: Vec<(String, String)>, pub thread: Option<(u32, i32)>, pub shared_memory: Option<(u32, u32)>, /** The process continues from a fork, with this stack pointer. */ pub fork: Option<u32>, /** What most programs ask first. */ pub begin: Begin }
/// What a process would hear if it asked at once: its descriptors, how its signals are set (`Req::Signals`), and its working directory as
/// `Req::Look` tells of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Begin { pub fds: Vec<Fd>, pub signals: (u64, u64, u64), /** Signals that are held back have come. */ pub waits: bool, pub cwd: Option<(At, Stat, Changes)> }

/// WASI right bits that the kernel acts on when a program gives them up.
pub const RIGHT_READ: u64 = 1 << 1;
pub const RIGHT_WRITE: u64 = 1 << 6;

/// Shared-memory replies: an i32 state (0 waiting, 1 chunk ready, 2 this process is over), an i32 total length, an i32 that says which
/// signals wait for the program (`DUE`, `HELD`), the two numbers of `Changes`, 4 unused bytes, then up to this many bytes.
pub const SHARED_HEADER: u32 = 24;
/// What an answer says of signals.
pub const DUE: u32 = 1;
pub const HELD: u32 = 2;
pub const SHARED_CHUNK: u32 = (MAX_IO + (64 << 10)) as u32;

pub fn encode<T: Serialize>(v: &T) -> Vec<u8> { postcard::to_stdvec(v).expect("USI types always encode") }
pub fn decode<T: DeserializeOwned>(b: &[u8]) -> Result<T> { postcard::from_bytes(b).map_err(|_| Error::new(Code::EINVAL, "malformed message")) }

macro_rules! accessors { ($($name:ident: $variant:ident($v:ident) -> $t:ty;)*) => { impl Val { pub fn limits(self) -> Result<(u64, u64)> { match self { Val::Limits(a, b) => Ok((a, b)), _ => Err(Error::new(Code::EIO, "unexpected answer")) } } pub fn span(self) -> Result<(f64, f64)> { match self { Val::Span(a, b) => Ok((a, b)), _ => Err(Error::new(Code::EIO, "unexpected reply")) } } $(pub fn $name(self) -> Result<$t> { match self { Val::$variant($v) => Ok($v), _ => Err(Error::new(Code::EIO, "unexpected reply")) } })* } } }
accessors! { system: System(v) -> Box<System>; events: Events(v) -> Vec<(u32, u64)>; lock: Lock(v) -> Option<LockInfo>; num: Num(v) -> u64; data: Data(v) -> Vec<u8>; text: Text(v) -> String; fd_info: FdInfo(v) -> FdInfo; stat: Stat(v) -> Stat; entries: Entries(v) -> Vec<DirEntry>; ready: Ready(v) -> Vec<u32>; status: Status(v) -> ExitStatus; procs: Procs(v) -> Vec<ProcInfo>; window_event: WindowEvent(v) -> Option<WindowEvent>; child: Child(v) -> Option<(Pid, ExitStatus)>; change: Change(v) -> Option<(Pid, Change)>; tty_mode: TtyMode(v) -> TtyMode; }
