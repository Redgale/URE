//! `/proc`, as far as URE knows the answers: each process and a few facts of the system, in the formats of Linux.
//! A file's text is made when it is opened, and it reads like an ordinary file of no size, as on Linux.
//! Times of the processor are not measured, so they are 0.
use super::{Kernel, Proc};
use std::rc::Rc;
use usi::{Code, DirEntry, Error, NodeKind, Pid, Result};

/// Clock ticks in a second, which `sysconf(_SC_CLK_TCK)` gives too.
const TICKS: f64 = 100.0;
const PER_PROCESS: [&str; 6] = ["cmdline", "comm", "fd", "mounts", "stat", "status"];
const SYSTEM: [&str; 3] = ["mounts", "stat", "uptime"];
/// There is one file system: the folder that the user chose, at `/`.
const MOUNTS: &str = "ure / ure rw 0 0\n";

pub(super) enum Node { Top, Process(Rc<Proc>), Fds(Rc<Proc>), Of(Rc<Proc>, &'static str), System(&'static str) }
impl Node {
    pub(super) fn is_dir(&self) -> bool { matches!(self, Node::Top | Node::Process(_) | Node::Fds(_)) }
    /// The path of a directory, which stays the same for those it is handed to: `/proc/self` is the process that opened it.
    pub(super) fn path(&self) -> String {
        match self { Node::Top => "/proc".into(), Node::Process(p) => format!("/proc/{}", p.pid), Node::Fds(p) => format!("/proc/{}/fd", p.pid), Node::Of(p, n) => format!("/proc/{}/{n}", p.pid), Node::System(n) => format!("/proc/{n}") }
    }
}

impl Kernel {
    /// What a path in `/proc` is. None when it is not in `/proc`.
    pub(super) fn proc_node(&self, me: &Proc, path: &str) -> Option<Result<Node>> {
        let rest = if path == "/proc" { "" } else { path.strip_prefix("/proc/")? };
        let missing = || Error::new(Code::ENOENT, path);
        let mut parts = rest.split('/').filter(|s| !s.is_empty());
        let Some(first) = parts.next() else { return Some(Ok(Node::Top)) };
        let process = if first == "self" { self.proc(me.pid) } else { first.parse::<Pid>().ok().and_then(|pid| self.proc(pid)).filter(|p| !p.reaped.get()) };
        Some(match (process, parts.next(), parts.next()) {
            (None, None, _) => SYSTEM.into_iter().find(|n| *n == first).map(Node::System).ok_or_else(missing),
            (None, ..) => Err(missing()),
            (Some(p), None, _) => Ok(Node::Process(p)),
            (Some(p), Some("fd"), None) => Ok(Node::Fds(p)),
            (Some(p), Some(n), None) => PER_PROCESS.into_iter().find(|x| *x == n).map(|n| Node::Of(p, n)).ok_or_else(missing),
            (Some(_), Some(_), Some(_)) => Err(missing()),
        })
    }
    pub(super) fn proc_list(&self, n: &Node) -> Result<Vec<DirEntry>> {
        let entry = |name: String, kind| DirEntry { name, kind, ino: 0 };
        Ok(match n {
            Node::Top => {
                let mut e: Vec<DirEntry> = self.procs.borrow().values().filter(|p| !p.reaped.get()).map(|p| entry(p.pid.to_string(), NodeKind::Dir)).collect();
                e.push(entry("self".into(), NodeKind::Dir));
                e.extend(SYSTEM.map(|n| entry(n.into(), NodeKind::File)));
                e
            }
            Node::Process(_) => PER_PROCESS.map(|n| entry(n.into(), if n == "fd" { NodeKind::Dir } else { NodeKind::File })).into(),
            Node::Fds(p) => p.fds.borrow().keys().map(|fd| entry(fd.to_string(), NodeKind::File)).collect(),
            _ => return Err(Code::ENOTDIR.into()),
        })
    }
    pub(super) fn proc_text(&self, me: &Proc, n: &Node) -> Result<Vec<u8>> {
        let now = self.clock.now_ms();
        Ok(match n {
            Node::Of(p, "cmdline") => p.argv.borrow().iter().flat_map(|a| a.bytes().chain([0])).collect(),
            Node::Of(_, "mounts") | Node::System("mounts") => MOUNTS.into(),
            Node::Of(p, "comm") => format!("{}\n", comm(p)).into_bytes(),
            Node::Of(p, "stat") => {
                let (state, _) = state(me, p);
                let pages = p.memory_bytes.get() / 4096;
                let start = ((p.started_ms - self.booted_ms) / 1000.0 * TICKS).max(0.0) as u64;
                // Fields 1 to 52 of proc_pid_stat(5); unknown ones are 0.
                let mut f: Vec<String> = vec![p.pid.to_string(), format!("({})", comm(p)), state.into(), p.ppid.to_string(), p.group.get().to_string(), p.session.to_string()];
                f.extend(["0", "-1", "4194304", "0", "0", "0", "0", "0", "0", "0", "0", "20", "0"].map(String::from));
                f.extend([p.threads.get().max(1).to_string(), "0".into(), start.to_string(), p.memory_bytes.get().to_string(), pages.to_string(), u64::MAX.to_string()]);
                f.resize(52, "0".into());
                format!("{}\n", f.join(" ")).into_bytes()
            }
            Node::Of(p, "status") => {
                let (state, long) = state(me, p);
                let kb = p.memory_bytes.get() / 1024;
                format!("Name:\t{}\nState:\t{state} ({long})\nTgid:\t{pid}\nPid:\t{pid}\nPPid:\t{}\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\nFDSize:\t{}\nVmSize:\t{kb} kB\nVmRSS:\t{kb} kB\nThreads:\t{}\n",
                    comm(p), p.ppid, p.max_fds.get(), p.threads.get().max(1), pid = p.pid).into_bytes()
            }
            Node::System("uptime") => format!("{:.2} 0.00\n", (now - self.booted_ms) / 1000.0).into_bytes(),
            Node::System("stat") => {
                let procs = self.procs.borrow();
                let running = procs.values().filter(|p| p.alive()).count();
                format!("cpu  0 0 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0 0 0\nintr 0\nctxt 0\nbtime {}\nprocesses {}\nprocs_running {running}\nprocs_blocked 0\n", (self.booted_ms / 1000.0) as u64, procs.len()).into_bytes()
            }
            _ => return Err(Code::EISDIR.into()),
        })
    }
}

/// The name of the program, as long as Linux keeps it.
fn comm(p: &Proc) -> String {
    let argv = p.argv.borrow();
    let name = argv.first().map_or("", |a| a.rsplit('/').next().unwrap_or(a));
    name.chars().take(15).collect()
}
/// Running is only the one asking; the others wait for something.
fn state(me: &Proc, p: &Proc) -> (&'static str, &'static str) {
    if !p.alive() { ("Z", "zombie") } else if p.stopped.get().is_some() { ("T", "stopped") } else if me.pid == p.pid { ("R", "running") } else { ("S", "sleeping") }
}
