//! `/proc`, as far as URE knows the answers: each process and a few facts of the system, in the formats of Linux.
//! A file's text is made when it is opened, and it reads like an ordinary file of no size, as on Linux. `/sys` holds the processors.
//! How long programs compute is known (work.rs), but not on which processor, so each has the same share.
use super::{File, Kernel, Proc};
use std::rc::Rc;
use usi::{Code, DirEntry, Error, NodeKind, Pid, Result};

/// Clock ticks in a second, which `sysconf(_SC_CLK_TCK)` gives too.
const TICKS: f64 = 100.0;
const PER_PROCESS: [&str; 11] = ["cmdline", "comm", "environ", "fd", "maps", "mountinfo", "mounts", "net", "stat", "statm", "status"];
/// Links to its folder, its program and `/` (`Kernel::proc_link`).
const LINKS: [&str; 3] = ["cwd", "exe", "root"];
/// The files of the system. The folders follow from them.
const SYSTEM: [&str; 27] = ["/proc/cpuinfo", "/proc/filesystems", "/proc/loadavg", "/proc/meminfo", "/proc/mounts",
    "/proc/net/dev", "/proc/net/route", "/proc/net/tcp", "/proc/net/tcp6", "/proc/net/udp", "/proc/net/udp6", "/proc/net/unix", "/proc/stat", "/proc/swaps", "/proc/uptime", "/proc/version",
    "/proc/sys/kernel/hostname", "/proc/sys/kernel/osrelease", "/proc/sys/kernel/ostype", "/proc/sys/kernel/pid_max", "/proc/sys/kernel/version",
    "/proc/sys/net/core/somaxconn", "/proc/sys/net/ipv4/ip_unprivileged_port_start",
    "/sys/devices/system/cpu/kernel_max", "/sys/devices/system/cpu/online", "/sys/devices/system/cpu/possible", "/sys/devices/system/cpu/present"];
const CPUS: &str = "/sys/devices/system/cpu";
/// There is one file system: the folder that the user chose, at `/`.
const MOUNTS: &str = "ure / ure rw,noatime 0 0\n";
/// The same with the number that its files have as their `st_dev`: 0:1.
const MOUNT_INFO: &str = "1 0 0:1 / / rw,noatime - ure ure rw\n";

pub(super) enum Node { Top, Process(Rc<Proc>), Fds(Rc<Proc>), Of(Rc<Proc>, &'static str), /** Of the system, not of a process. */ Folder(String), System(&'static str) }
pub(super) fn inode(path: &str) -> u64 { 0xf000_0000 | path.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) as u64 & 0x0fff_ffff }
impl Node {
    pub(super) fn is_dir(&self) -> bool { matches!(self, Node::Top | Node::Folder(_) | Node::Process(_) | Node::Fds(_)) }
    /// A number of its own, the same each time, behind those that files get.
    pub(super) fn ino(&self) -> u64 { inode(&self.path()) }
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
        if path == "/dev/pts" { return Some(Ok(Node::Folder(path.into()))); }
        if path == "/dev/fd" { return Some(self.proc(me.pid).map(Node::Fds).ok_or_else(missing)); }
        if path.starts_with("/dev/") { return Some(Err(missing())); }
        if path == "/sys" || path.starts_with("/sys/") { return Some(self.system_node(path).ok_or_else(missing)); }
        let rest = if path == "/proc" { "" } else { path.strip_prefix("/proc/")? };
        let mut parts = rest.split('/').filter(|s| !s.is_empty());
        let Some(first) = parts.next() else { return Some(Ok(Node::Top)) };
        let process = if first == "self" { self.proc(me.pid) } else { first.parse::<Pid>().ok().and_then(|pid| self.proc(pid)).filter(|p| self.listed(p)) };
        Some(match (process, parts.next(), parts.next()) {
            (None, ..) => self.system_node(path).ok_or_else(missing),
            (Some(p), None, _) => Ok(Node::Process(p)),
            (Some(p), Some("fd"), None) => Ok(Node::Fds(p)),
            // All processes are in the same network.
            (Some(_), Some("net"), name) => self.system_node(&["/proc/net", name.unwrap_or("")].join(if name.is_some() { "/" } else { "" })).ok_or_else(missing),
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
            return [of(&["clipboard", "dsp"], NodeKind::Device), of(&["fd"], NodeKind::Link), of(&["full", "null", "ptmx"], NodeKind::Device), of(&["pts"], NodeKind::Dir), of(&["random"], NodeKind::Device), of(&["shm"], NodeKind::Dir), of(&["stderr", "stdin", "stdout"], NodeKind::Link), of(&["tty", "urandom", "zero"], NodeKind::Device)].concat();
        }
        if folder == "/dev/pts" { return self.ttys.borrow().iter().filter(|(_, t)| t.upgrade().is_some_and(|t| !t.is_hung_up())).map(|(n, _)| DirEntry { name: n.to_string(), kind: NodeKind::Device, ino: *n as u64 + 3 }).collect(); }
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
                let mut e: Vec<DirEntry> = self.procs.borrow().values().filter(|p| p.ppid == 0 || self.listed(p)).map(|p| entry(p.pid.to_string(), NodeKind::Dir)).collect();
                e.push(entry("self".into(), NodeKind::Dir));
                e.extend(self.system_list("/proc"));
                e
            }
            Node::Folder(path) => self.system_list(path),
            Node::Process(_) => PER_PROCESS.map(|n| entry(n.into(), if n == "fd" || n == "net" { NodeKind::Dir } else { NodeKind::File })).into_iter().chain(LINKS.map(|n| entry(n.into(), NodeKind::Link))).collect(),
            Node::Fds(p) => p.fds.borrow().keys().map(|fd| entry(fd.to_string(), NodeKind::File)).collect(),
            _ => return Err(Code::ENOTDIR.into()),
        })
    }
    pub(super) fn proc_text(&self, me: &Proc, n: &Node) -> Result<Vec<u8>> {
        let now = self.clock.steady_ms();
        Ok(match n {
            Node::Of(p, "cmdline") => p.argv.borrow().iter().flat_map(|a| a.bytes().chain([0])).collect(),
            Node::Of(_, "mounts") | Node::System("/proc/mounts") => MOUNTS.into(),
            Node::Of(_, "mountinfo") => MOUNT_INFO.into(),
            // The memory of a program for WebAssembly is one piece, without its code. But programs look here for the file they come from.
            Node::Of(p, "maps") => {
                let (all, exe) = (p.memory_bytes.get(), p.exe.borrow());
                if exe.is_empty() || all <= 0x1_0000 { format!("00000000-{all:08x} rw-p 00000000 00:00 0 \n") }
                else { format!("{:<73}{exe}\n00010000-{all:08x} rw-p 00000000 00:00 0 \n", format!("00000000-00010000 r-xp 00000000 00:01 {}", self.vfs.ino(&exe))) }.into_bytes()
            }
            Node::Of(p, "comm") => format!("{}\n", comm(p)).into_bytes(),
            Node::Of(p, "stat") => {
                let (state, _) = state(me, p);
                let pages = p.memory_bytes.get() / 4096;
                let start = ((p.started_ms - self.booted_ms) / 1000.0 * TICKS).max(0.0) as u64;
                // Fields 1 to 52 of proc_pid_stat(5); unknown ones are 0.
                let mut f: Vec<String> = vec![p.pid.to_string(), format!("({})", comm(p)), state.into(), self.parent(p).to_string(), p.group.get().to_string(), p.sid.get().to_string()];
                // The terminal by Linux's number, and the group in its foreground.
                f.extend(p.terminal.borrow().as_ref().map_or(["0".into(), "-1".into()], |t| { let n = t.number.get(); [(n & 0xff | 136 << 8 | (n & !0xff) << 12).to_string(), t.group().to_string()] }));
                f.extend(["4194304", "0", "0", "0", "0", "0", "0", "0", "0"].map(String::from));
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
                    comm(p), self.parent(p), p.max_fds.get(), p.threads.get().max(1), pid = p.pid).into_bytes()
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
            "/proc/net/dev" => {
                let none = [0; 8].map(|n| format!(" {n:>7}")).concat();
                format!("Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo:{none}{none}\n")
            }
            "/proc/net/route" => "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT                                                       \n".into(),
            _ if name.starts_with("/proc/net/") => self.sockets(&name[10..]),
            "/proc/swaps" => "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n".into(),
            "/proc/uptime" => format!("{:.2} {:.2}\n", (now - self.booted_ms) / 1000.0, ((now - self.booted_ms) * cores as f64 - self.load.total_ms(now)).max(0.0) / 1000.0),
            "/proc/version" => format!("Linux version {} (URE {})\n", usi::LINUX_RELEASE, env!("CARGO_PKG_VERSION")),
            "/proc/sys/kernel/hostname" => "ure\n".into(),
            "/proc/sys/kernel/osrelease" => format!("{}\n", usi::LINUX_RELEASE),
            "/proc/sys/kernel/ostype" => "Linux\n".into(),
            "/proc/sys/kernel/pid_max" => "4194304\n".into(),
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

impl Kernel {
    /// The sockets of all programs, as Linux lists them: `tcp`, `tcp6`, `udp`, `udp6` or `unix`.
    fn sockets(&self, which: &str) -> String {
        struct One { ino: u64, name: String, peer: String, listens: bool, joined: bool, datagram: bool }
        let mut all: std::collections::BTreeMap<u64, One> = Default::default();
        for p in self.procs.borrow().values() {
            for d in p.fds.borrow().values() {
                let (ino, name, peer, listens, datagram) = match &d.file {
                    File::Socket(s) => (Rc::as_ptr(s) as u64, s.name(false), s.name(true), s.listens(), false),
                    File::Datagram(s) => (Rc::as_ptr(s) as u64, s.name(false), s.name(true), false, true),
                    _ => continue,
                };
                all.insert(ino, One { ino, name: name.unwrap_or_default(), joined: peer.is_ok(), peer: peer.unwrap_or_default(), listens, datagram });
            }
        }
        if which == "unix" {
            let of = |s: &One| !s.name.contains("]:") && (s.name.is_empty() || super::socket::local(&s.name));
            return ["Num       RefCount Protocol Flags    Type St Inode Path\n".into()].into_iter().chain(all.values().filter(|s| of(s)).map(|s| {
                let state = if s.joined { 3 } else { 1 };
                format!("{:016x}: 00000002 00000000 {:08x} {:04x} {state:02x} {}{}{}\n", 0, (s.listens as u32) << 16, 1 + s.datagram as u32, s.ino, if s.name.is_empty() { "" } else { " " }, s.name)
            })).collect();
        }
        let (six, datagram) = (which.ends_with('6'), which.starts_with("udp"));
        let none = if six { "[::]:0" } else { "0.0.0.0:0" };
        let pad = if six { 38 } else { 14 };
        let head = format!("  sl  {:<pad$}{:<pad$}st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n", "local_address", "rem_address");
        // One that has no port yet is in no list.
        let of = |s: &&One| s.datagram == datagram && !super::socket::local(&s.name) && s.name.starts_with('[') == six && !s.name.ends_with(":0") && !s.name.is_empty();
        let line = |(n, s): (usize, &One)| {
            let state = if s.listens { 10 } else if s.joined { 1 } else { 7 };
            Some(format!("{n:4}: {} {} {state:02X} 00000000:00000000 00:00000000 00000000  1000        0 {} 1 0000000000000000 100 0 0 10 0\n", hexadecimal(&s.name)?, hexadecimal(if s.peer.is_empty() { none } else { &s.peer })?, s.ino))
        };
        head + &all.values().filter(of).enumerate().filter_map(line).collect::<String>()
    }
}
/// An address and a port as `/proc/net` writes them: the address in words of the processor.
fn hexadecimal(name: &str) -> Option<String> {
    let a: std::net::SocketAddr = name.parse().ok()?;
    let bytes = match a.ip() { std::net::IpAddr::V4(a) => a.octets().to_vec(), std::net::IpAddr::V6(a) => a.octets().to_vec() };
    Some(format!("{}:{:04X}", bytes.chunks(4).map(|w| format!("{:08X}", u32::from_le_bytes([w[0], w[1], w[2], w[3]]))).collect::<String>(), a.port()))
}

fn ticks(ms: f64) -> u64 { (ms / 1000.0 * TICKS).max(0.0) as u64 }
/// The name of the program, as long as Linux keeps it.
pub(super) fn comm(p: &Proc) -> String {
    if let Some(n) = &*p.name.borrow() { return n.clone(); }
    let argv = p.argv.borrow();
    let name = argv.first().map_or("", |a| a.rsplit('/').next().unwrap_or(a));
    name.chars().take(15).collect()
}
/// Running are the one asking and those that ask for nothing.
fn state(me: &Proc, p: &Proc) -> (&'static str, &'static str) {
    if !p.alive() { ("Z", "zombie") } else if p.stopped.get().is_some() { ("T", "stopped") } else if me.pid == p.pid || p.work.computing() { ("R", "running") } else { ("S", "sleeping") }
}
