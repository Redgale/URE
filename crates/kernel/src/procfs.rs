//! `/proc`, as far as URE knows the answers: each process and a few facts of the system, in the formats of Linux.
//! A file's text is made when it is opened, and it reads like an ordinary file of no size, as on Linux. `/sys` holds the processors.
//! How long programs compute is known (work.rs), but not on which processor, so each has the same share.
use super::{Kernel, Proc};
use std::rc::Rc;
use usi::{Code, DirEntry, Error, NodeKind, Pid, Result};

/// Clock ticks in a second, which `sysconf(_SC_CLK_TCK)` gives too.
const TICKS: f64 = 100.0;
const PER_PROCESS: [&str; 8] = ["cmdline", "comm", "environ", "fd", "mounts", "stat", "statm", "status"];
/// The files of the system. The folders follow from them.
const SYSTEM: [&str; 20] = ["/proc/cpuinfo", "/proc/filesystems", "/proc/loadavg", "/proc/meminfo", "/proc/mounts", "/proc/stat", "/proc/swaps", "/proc/uptime", "/proc/version",
    "/proc/sys/kernel/hostname", "/proc/sys/kernel/osrelease", "/proc/sys/kernel/ostype", "/proc/sys/kernel/pid_max", "/proc/sys/kernel/version",
    "/proc/sys/net/core/somaxconn", "/proc/sys/net/ipv4/ip_unprivileged_port_start",
    "/sys/devices/system/cpu/kernel_max", "/sys/devices/system/cpu/online", "/sys/devices/system/cpu/possible", "/sys/devices/system/cpu/present"];
const CPUS: &str = "/sys/devices/system/cpu";
/// There is one file system: the folder that the user chose, at `/`.
const MOUNTS: &str = "ure / ure rw,noatime 0 0\n";

pub(super) enum Node { Top, Process(Rc<Proc>), Fds(Rc<Proc>), Of(Rc<Proc>, &'static str), /** Of the system, not of a process. */ Folder(String), System(&'static str) }
impl Node {
    pub(super) fn is_dir(&self) -> bool { matches!(self, Node::Top | Node::Folder(_) | Node::Process(_) | Node::Fds(_)) }
    /// The path of a directory, which stays the same for those it is handed to: `/proc/self` is the process that opened it.
    pub(super) fn path(&self) -> String {
        match self { Node::Top => "/proc".into(), Node::Process(p) => format!("/proc/{}", p.pid), Node::Fds(p) => format!("/proc/{}/fd", p.pid), Node::Of(p, n) => format!("/proc/{}/{n}", p.pid), Node::Folder(n) => n.clone(), Node::System(n) => n.to_string() }
    }
}

impl Kernel {
    /// What a path in `/proc` is. None when it is not in `/proc`.
    pub(super) fn proc_node(&self, me: &Proc, path: &str) -> Option<Result<Node>> {
        let missing = || Error::new(Code::ENOENT, path);
        if path == "/dev" { return Some(Ok(Node::Folder(path.into()))); }
        if path == "/dev/fd" { return Some(self.proc(me.pid).map(Node::Fds).ok_or_else(missing)); }
        if path.starts_with("/dev/") { return Some(Err(missing())); }
        if path == "/sys" || path.starts_with("/sys/") { return Some(self.system_node(path).ok_or_else(missing)); }
        let rest = if path == "/proc" { "" } else { path.strip_prefix("/proc/")? };
        let mut parts = rest.split('/').filter(|s| !s.is_empty());
        let Some(first) = parts.next() else { return Some(Ok(Node::Top)) };
        let process = if first == "self" { self.proc(me.pid) } else { first.parse::<Pid>().ok().and_then(|pid| self.proc(pid)).filter(|p| !p.reaped.get()) };
        Some(match (process, parts.next(), parts.next()) {
            (None, ..) => self.system_node(path).ok_or_else(missing),
            (Some(p), None, _) => Ok(Node::Process(p)),
            (Some(p), Some("fd"), None) => Ok(Node::Fds(p)),
            (Some(p), Some(n), None) => PER_PROCESS.into_iter().find(|x| *x == n).map(|n| Node::Of(p, n)).ok_or_else(missing),
            (Some(_), Some(_), Some(_)) => Err(missing()),
        })
    }
    fn system_node(&self, path: &str) -> Option<Node> {
        if let Some(n) = SYSTEM.into_iter().find(|n| *n == path) { return Some(Node::System(n)); }
        let cpu = path.strip_prefix(CPUS).and_then(|p| p.strip_prefix("/cpu")).and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n < self.machine.cores);
        (cpu || SYSTEM.iter().any(|n| n.strip_prefix(path).is_some_and(|rest| rest.starts_with('/')))).then(|| Node::Folder(path.into()))
    }
    /// What lies in a folder of the system.
    fn system_list(&self, folder: &str) -> Vec<DirEntry> {
        if folder == "/dev" {
            let of = |names: &[&str], kind| names.iter().map(|n| DirEntry { name: n.to_string(), kind, ino: 0 }).collect::<Vec<_>>();
            return [of(&["fd"], NodeKind::Link), of(&["full", "null", "random"], NodeKind::Device), of(&["stderr", "stdin", "stdout"], NodeKind::Link), of(&["tty", "urandom", "zero"], NodeKind::Device)].concat();
        }
        let mut all: Vec<DirEntry> = vec![];
        for rest in SYSTEM.iter().filter_map(|n| n.strip_prefix(folder)?.strip_prefix('/')) {
            let (name, kind) = rest.split_once('/').map_or((rest, NodeKind::File), |(name, _)| (name, NodeKind::Dir));
            if all.last().is_none_or(|e| e.name != name) { all.push(DirEntry { name: name.into(), kind, ino: 0 }); }
        }
        if folder == CPUS { all.extend((0..self.machine.cores).map(|n| DirEntry { name: format!("cpu{n}"), kind: NodeKind::Dir, ino: 0 })); }
        all
    }
    pub(super) fn proc_list(&self, n: &Node) -> Result<Vec<DirEntry>> {
        let entry = |name: String, kind| DirEntry { name, kind, ino: 0 };
        Ok(match n {
            Node::Top => {
                let mut e: Vec<DirEntry> = self.procs.borrow().values().filter(|p| !p.reaped.get()).map(|p| entry(p.pid.to_string(), NodeKind::Dir)).collect();
                e.push(entry("self".into(), NodeKind::Dir));
                e.extend(self.system_list("/proc"));
                e
            }
            Node::Folder(path) => self.system_list(path),
            Node::Process(_) => PER_PROCESS.map(|n| entry(n.into(), if n == "fd" { NodeKind::Dir } else { NodeKind::File })).into(),
            Node::Fds(p) => p.fds.borrow().keys().map(|fd| entry(fd.to_string(), NodeKind::File)).collect(),
            _ => return Err(Code::ENOTDIR.into()),
        })
    }
    pub(super) fn proc_text(&self, me: &Proc, n: &Node) -> Result<Vec<u8>> {
        let now = self.clock.now_ms();
        Ok(match n {
            Node::Of(p, "cmdline") => p.argv.borrow().iter().flat_map(|a| a.bytes().chain([0])).collect(),
            Node::Of(_, "mounts") | Node::System("/proc/mounts") => MOUNTS.into(),
            Node::Of(p, "comm") => format!("{}\n", comm(p)).into_bytes(),
            Node::Of(p, "stat") => {
                let (state, _) = state(me, p);
                let pages = p.memory_bytes.get() / 4096;
                let start = ((p.started_ms - self.booted_ms) / 1000.0 * TICKS).max(0.0) as u64;
                // Fields 1 to 52 of proc_pid_stat(5); unknown ones are 0.
                let mut f: Vec<String> = vec![p.pid.to_string(), format!("({})", comm(p)), state.into(), p.ppid.to_string(), p.group.get().to_string(), p.session.to_string()];
                f.extend(["0", "-1", "4194304", "0", "0", "0", "0", "0", "0", "0", "0"].map(String::from));
                f.extend([(20 + p.nice.get()).to_string(), p.nice.get().to_string()]);
                f.extend([p.threads.get().max(1).to_string(), "0".into(), start.to_string(), p.memory_bytes.get().to_string(), pages.to_string(), u64::MAX.to_string()]);
                f[13] = ticks(p.work.ms(now)).to_string(); f[15] = ticks(p.work.children.get()).to_string();
                f.resize(52, "0".into());
                format!("{}\n", f.join(" ")).into_bytes()
            }
            Node::Of(p, "status") => {
                let (state, long) = state(me, p);
                let kb = p.memory_bytes.get() / 1024;
                format!("Name:\t{}\nState:\t{state} ({long})\nTgid:\t{pid}\nPid:\t{pid}\nPPid:\t{}\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\nFDSize:\t{}\nVmSize:\t{kb} kB\nVmRSS:\t{kb} kB\nThreads:\t{}\n",
                    comm(p), p.ppid, p.max_fds.get(), p.threads.get().max(1), pid = p.pid).into_bytes()
            }
            // Of one's own terminal, as with signals: there may be secrets in it.
            Node::Of(p, "environ") => {
                if me.ppid != 0 && me.session != p.session { return Err(Code::EACCES.into()); }
                p.env.borrow().iter().flat_map(|(k, v)| format!("{k}={v}\0").into_bytes()).collect()
            }
            Node::Of(p, "statm") => { let pages = p.memory_bytes.get() / 4096; format!("{pages} {pages} 0 0 0 {pages} 0\n").into_bytes() }
            Node::System(name) => self.system_text(name, now).into_bytes(),
            _ => return Err(Code::EISDIR.into()),
        })
    }
    fn system_text(&self, name: &str, now: f64) -> String {
        let cores = self.machine.cores.max(1);
        let kb = |label: &str, bytes: u64| format!("{:<15}{:>9} kB\n", format!("{label}:"), bytes / 1024);
        match name {
            // The name comes first, as programs that do not know this kind of processor take the first line they do know.
            "/proc/cpuinfo" => (0..cores).map(|n| format!("model name\t: WebAssembly in {}\nprocessor\t: {n}\ncpu cores\t: {cores}\n\n", self.machine.browser)).collect(),
            "/proc/filesystems" => "nodev\tproc\nnodev\tsysfs\nnodev\ture\n".into(),
            "/proc/loadavg" => {
                let s = self.system();
                let computing = self.procs.borrow().values().filter(|p| p.work.computing()).count();
                format!("{:.2} {:.2} {:.2} {}/{} {}\n", s.loads[0], s.loads[1], s.loads[2], computing.max(1), s.processes, self.next_pid.get() - 1)
            }
            "/proc/meminfo" => {
                let s = self.system();
                let free = s.memory - s.used;
                [("MemTotal", s.memory), ("MemFree", free), ("MemAvailable", free), ("Buffers", 0), ("Cached", 0), ("SwapCached", 0), ("SwapTotal", 0), ("SwapFree", 0), ("Shmem", 0), ("SReclaimable", 0)].map(|(l, b)| kb(l, b)).concat()
            }
            "/proc/stat" => {
                let (used, all) = (self.load.total_ms(now), (now - self.booted_ms) * cores as f64);
                let line = |name: String, share: f64| format!("{name} {} 0 0 {} 0 0 0 0 0 0\n", ticks(used * share), ticks((all - used) * share));
                let procs = self.procs.borrow();
                let cpus: String = (0..cores).map(|n| line(format!("cpu{n}"), 1.0 / cores as f64)).collect();
                format!("{}{cpus}intr 0\nctxt {}\nbtime {}\nprocesses {}\nprocs_running {}\nprocs_blocked 0\n", line("cpu ".into(), 1.0), procs.values().map(|p| p.syscalls.get()).sum::<u64>(), (self.booted_ms / 1000.0) as u64,
                    self.next_pid.get() - 1, procs.values().filter(|p| p.work.computing()).count().max(1))
            }
            "/proc/swaps" => "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n".into(),
            "/proc/uptime" => format!("{:.2} {:.2}\n", (now - self.booted_ms) / 1000.0, ((now - self.booted_ms) * cores as f64 - self.load.total_ms(now)).max(0.0) / 1000.0),
            "/proc/version" => format!("Linux version {} (URE {})\n", usi::LINUX_RELEASE, env!("CARGO_PKG_VERSION")),
            "/proc/sys/kernel/hostname" => "ure\n".into(),
            "/proc/sys/kernel/osrelease" => format!("{}\n", usi::LINUX_RELEASE),
            "/proc/sys/kernel/ostype" => "Linux\n".into(),
            "/proc/sys/kernel/pid_max" => format!("{}\n", i32::MAX),
            "/proc/sys/net/core/somaxconn" => "4096\n".into(),
            // Every port is for everybody.
            "/proc/sys/net/ipv4/ip_unprivileged_port_start" => "0\n".into(),
            "/proc/sys/kernel/version" => format!("URE {}\n", env!("CARGO_PKG_VERSION")),
            "/sys/devices/system/cpu/kernel_max" => format!("{}\n", cores - 1),
            _ if cores == 1 => "0\n".into(),
            _ => format!("0-{}\n", cores - 1),
        }
    }
}

fn ticks(ms: f64) -> u64 { (ms / 1000.0 * TICKS).max(0.0) as u64 }
/// The name of the program, as long as Linux keeps it.
fn comm(p: &Proc) -> String {
    let argv = p.argv.borrow();
    let name = argv.first().map_or("", |a| a.rsplit('/').next().unwrap_or(a));
    name.chars().take(15).collect()
}
/// Running are the one asking and those that ask for nothing.
fn state(me: &Proc, p: &Proc) -> (&'static str, &'static str) {
    if !p.alive() { ("Z", "zombie") } else if p.stopped.get().is_some() { ("T", "stopped") } else if me.pid == p.pid || p.work.computing() { ("R", "running") } else { ("S", "sleeping") }
}
