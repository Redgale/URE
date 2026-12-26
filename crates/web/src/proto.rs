//! Messages between the desktop (page) and the kernel worker. Both ends come from the same file, so no versioning is needed.
use serde::{Deserialize, Serialize};
use usi::{ExitStatus, Grant, Pid, ProcInfo, Reply, Req, SpawnArgs, WindowEvent};

#[derive(Debug, Serialize, Deserialize)]
pub enum ToKernel {
    /// Attachment: the folder's handle, or nothing for a temporary in-memory root.
    Inspect,
    /// Opens the inspected root, installing or upgrading first when needed. Attachment: the system image.
    Open,
    /// The built-in programs for the open root, which other workers unpack.
    Arriving(Arrival),
    Call(Req),
    /// Changes another process's permissions. Only the desktop can ask for this.
    SetGrants(Pid, Vec<Grant>),
    TermOpen { term: u32, cols: u16, rows: u16, args: SpawnArgs },
    TermInput { term: u32, data: Vec<u8> },
    TermResize { term: u32, cols: u16, rows: u16 },
    TermAck { term: u32, bytes: u32 },
    TermClose { term: u32 },
    WindowEvent { window: u32, event: WindowEvent },
    /// The window's latest picture is on the screen.
    WindowShown { window: u32 },
    /// This many frames of a sound have been played since the drop that began `generation` (ADR 0026).
    SoundPlayed { sound: u32, generation: u32, frames: u64 },
    /// The user copied text, here or outside URE and pasted it here.
    Copied(String),
    /// The user's answer to `FromKernel::Choose`: None when cancelled.
    Chosen { choice: u32, paths: Option<Vec<String>> },
}
/// How far the workers are that unpack the built-in programs and put them into the folder.
#[derive(Debug, Serialize, Deserialize)]
pub enum Arrival {
    /// First: which programs there are, the sizes of the pieces that their contents come in, which files the user has removed, and those
    /// in the folder that are about to give way.
    Show { index: kernel::builtin::Index, pieces: Vec<u64>, removed: Vec<String>, busy: Vec<String> },
    /// Attachment: the piece, as a Blob.
    Piece(u32),
    /// These have given way.
    Here(Vec<String>),
    /** In percent. */ Progress(u32),
    /// Nothing more comes. Whether the folder has the programs now.
    Settled(bool),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RootState { Empty, Foreign { files: usize }, Ready { version: String }, Incomplete, Newer { format: u32 }, Damaged }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Opened { pub upgraded: bool, /** The id of the built-in programs that the folder has. */ pub programs: Option<String>, pub restored: Vec<String>, pub conflicts: Vec<(String, String)>, /** Why crash protection is off, if it is. */ pub no_journal: Option<String>, /** Why the built-in packages are missing, if they are. */ pub no_packages: Option<String> }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnsavedInfo { pub files: usize, pub bytes: u64, pub blocked: Option<String> }

#[derive(Debug, Serialize, Deserialize)]
pub enum WindowMsg { /** `owner` is another window's id. */ Open { pid: Pid, title: String, width: u32, height: u32, owner: Option<u32>, popup: bool, transparent: bool, at: Option<(i32, i32)> }, Title(String), Set(usi::WindowSetting), /** Attachment: the pixels. */ Frame { width: u32, height: u32 }, Close }

/// What the desktop has to do to a program's sound. `Play`'s interleaved PCM travels beside the message.
#[derive(Debug, Serialize, Deserialize)]
pub enum SoundMsg { Open { pid: Pid, rate: u32, channels: u32, format: usi::SoundFormat }, Play { generation: u32 }, Pause(bool), Drop { generation: u32 }, Close }

#[derive(Debug, Serialize, Deserialize)]
pub enum FromKernel {
    Inspected { id: u32, result: usi::Result<RootState> },
    Opened { id: u32, result: usi::Result<Opened> },
    Reply { id: u32, reply: Reply },
    TermOutput { term: u32, #[serde(with = "serde_bytes")] data: Vec<u8> },
    TermExited { term: u32, status: ExitStatus },
    Processes(Vec<ProcInfo>),
    Unsaved(UnsavedInfo),
    Window { window: u32, change: WindowMsg },
    Sound { sound: u32, change: SoundMsg },
    /// A program copied this.
    Copied(String),
    /// Something went wrong that no call is waiting for.
    Problem(String),
    /// A program asks the user for files (ADR 0024). `owner` is a window's id. Answered with `ToKernel::Chosen`.
    Choose { choice: u32, pid: Pid, ask: usi::Choosing, owner: Option<u32> },
    /// A program opens a terminal. `ToKernel::Chosen` answers when it is closed.
    Terminal { choice: u32, ask: usi::Terminal },
}
