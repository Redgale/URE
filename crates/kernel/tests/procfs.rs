//! `/proc`: what Linux tells about each process, in its formats, which programs like `ps` and the JDK read.
mod common;
use common::*;
use usi::*;

impl T {
    /// A file read whole by a process, as programs read these: until the end.
    async fn whole(&self, pid: Pid, path: &str) -> Result<String> {
        let fd = self.fd(pid, path, R).await?;
        let mut all = vec![];
        loop { let b = self.k.call(pid, Req::Read { fd, len: 7, at: None }).await?.data()?; if b.is_empty() { break; } all.extend(b); }
        self.k.call(pid, Req::Close { fd }).await?;
        Ok(String::from_utf8(all).unwrap())
    }
    async fn names(&self, path: &str) -> Vec<String> {
        let fd = self.fd(self.d, path, OpenFlags { directory: true, ..R }).await.unwrap();
        let Val::Entries(e) = self.c(Req::Readdir { fd }).await.unwrap() else { panic!() };
        self.c(Req::Close { fd }).await.unwrap();
        e.into_iter().map(|e| e.name).collect()
    }
    async fn kind(&self, path: &str) -> (NodeKind, u64) { let Val::Stat(s) = self.c(Req::Stat { at: path.into() }).await.unwrap() else { panic!() }; (s.kind, s.size) }
}

t!(processes_in_proc, |t| {
    let c = t.spawn(&["/bin/cat", "an argument"], |_| {}).await.unwrap();
    // It waits for input.
    let mut reads = Box::pin(t.k.call(c, Req::Read { fd: 0, len: 1, at: None }));
    assert!(blocked(&mut reads).await);
    let stat = t.whole(t.d, &format!("/proc/{c}/stat")).await.unwrap();
    let f: Vec<&str> = stat.trim_end().split(' ').collect();
    // pid (comm) state ppid pgrp session ... num_threads (20) ... starttime (22) in clock ticks since the system started.
    assert_eq!((f[0], f[1], f[2], f[3]), (&*c.to_string(), "(cat)", "S", &*t.d.to_string()), "{stat}");
    assert_eq!((f.len(), f[19], f[21]), (52, "1", "0"), "{stat}");
    assert!(stat.ends_with('\n'));
    assert_eq!(t.whole(t.d, &format!("/proc/{c}/cmdline")).await.unwrap(), "/bin/cat\0an argument\0");
    assert_eq!(t.whole(t.d, &format!("/proc/{c}/comm")).await.unwrap(), "cat\n");
    let status = t.whole(t.d, &format!("/proc/{c}/status")).await.unwrap();
    for line in ["Name:\tcat\n", "State:\tS (sleeping)\n", &format!("Pid:\t{c}\n"), &format!("PPid:\t{}\n", t.d), "Threads:\t1\n"] { assert!(status.contains(line), "{line:?} in {status}"); }
    // A process reading its own.
    assert!(t.whole(c, "/proc/self/stat").await.unwrap().starts_with(&format!("{c} (cat) R ")));
    assert_eq!(t.whole(c, "/proc/self/cmdline").await.unwrap(), "/bin/cat\0an argument\0");
    // The system's.
    assert!(t.whole(t.d, "/proc/stat").await.unwrap().contains("\nbtime 1700000000\n"));
    // Links to its program and folders, also as part of a path.
    let link = |path: String| t.k.call(t.d, Req::LinkRead { at: path.as_str().into() });
    for (name, to) in [("exe", "/usr/bin/cat"), ("cwd", "/"), ("root", "/")] { assert_eq!(link(format!("/proc/{c}/{name}")).await, Ok(Val::Text(to.into()))); }
    assert_eq!((t.kind(&format!("/proc/{c}/cwd/bin")).await.0, t.kind(&format!("/proc/{c}/exe")).await.0), (NodeKind::Dir, NodeKind::File)); assert!(t.names(&format!("/proc/{c}")).await.contains(&"exe".into()));
    // One file system, the user's folder, as the JDK's file stores look it up.
    assert_eq!(t.whole(t.d, "/proc/mounts").await.unwrap(), "ure / ure rw,noatime 0 0\n");
    assert_eq!(t.whole(c, "/proc/self/mountinfo").await.unwrap(), "1 0 0:1 / / rw,noatime - ure ure rw\n");
    assert_eq!(t.whole(c, "/proc/self/mounts").await.unwrap(), "ure / ure rw,noatime 0 0\n");
    let up = t.whole(t.d, "/proc/uptime").await.unwrap();
    assert!(up.ends_with('\n') && up.split(' ').count() == 2, "{up}");
    // Like Linux these files have no size, and the directories list what there is.
    assert_eq!(t.kind("/proc").await.0, NodeKind::Dir);
    assert_eq!(t.kind(&format!("/proc/{c}")).await.0, NodeKind::Dir);
    assert_eq!(t.kind(&format!("/proc/{c}/stat")).await, (NodeKind::File, 0));
    let top = t.names("/proc").await;
    for n in [c.to_string(), t.d.to_string(), "self".into(), "stat".into(), "uptime".into(), "mounts".into()] { assert!(top.contains(&n), "{n} in {top:?}"); }
    assert_eq!(t.names(&format!("/proc/{c}")).await, ["cmdline", "comm", "environ", "fd", "maps", "mountinfo", "mounts", "net", "stat", "statm", "status", "cwd", "exe", "root"]);
    let fds = t.names(&format!("/proc/{c}/fd")).await;
    assert_eq!(fds[..3], ["0", "1", "2"]);
    let more = t.fd(c, "/proc/self/comm", R).await.unwrap();
    assert!(!fds.contains(&more.to_string()) && t.names(&format!("/proc/{c}/fd")).await.contains(&more.to_string()));
    // Nothing there is written, and what is not there is missing.
    err!(t.fd(t.d, &format!("/proc/{c}/stat"), OpenFlags { write: true, ..R }), EACCES);
    err!(t.fd(t.d, "/proc/new", OpenFlags { write: true, create: true, ..R }), ENOENT);
    err!(t.fd(t.d, &format!("/proc/{c}/other"), R), ENOENT);
    err!(t.fd(t.d, "/proc/4000/stat", R), ENOENT);
    // An ended process shows until its parent is told, as a zombie.
    t.c(Req::Kill { pid: c, signal: Signal::Term }).await.unwrap();
    assert!(t.whole(t.d, &format!("/proc/{c}/stat")).await.unwrap().starts_with(&format!("{c} (cat) Z ")));
    t.c(Req::Wait { pid: c }).await.unwrap();
    err!(t.fd(t.d, &format!("/proc/{c}/stat"), R), ENOENT);
    assert!(!t.names("/proc").await.contains(&c.to_string()));
});

t!(what_the_system_says_of_itself, |t| {
    let r = async |p: &str| t.whole(t.d, p).await.unwrap();
    let cpus = r("/proc/cpuinfo").await;
    assert_eq!((cpus.matches("processor\t: ").count(), cpus.matches("model name\t: WebAssembly in Chrome 158\n").count()), (4, 4), "{cpus}");
    let c = t.spawn(&["/bin/cat"], |a| a.env = Some(vec![("A".into(), "b c".into())])).await.unwrap();
    t.k.note_memory(c, 64 << 20);
    let memory = r("/proc/meminfo").await;
    for line in ["MemTotal:        8388608 kB\n", "MemFree:         8323072 kB\n", "MemAvailable:    8323072 kB\n", "SwapTotal:             0 kB\n"] { assert!(memory.contains(line), "{line:?} in {memory}"); }
    assert_eq!(r(&format!("/proc/{c}/statm")).await, "16384 16384 0 0 0 16384 0\n");
    assert_eq!(r("/proc/sys/kernel/hostname").await, "ure\n");
    assert_eq!(r("/proc/sys/kernel/osrelease").await, format!("{LINUX_RELEASE}\n"));
    assert!(r("/proc/version").await.starts_with(&format!("Linux version {LINUX_RELEASE} ")));
    assert_eq!(r("/proc/swaps").await.lines().count(), 1);
    assert!(r("/proc/filesystems").await.contains("\ture\n"));
    assert_eq!(r("/sys/devices/system/cpu/online").await, "0-3\n");
    // Folders follow from what lies in them.
    assert_eq!(t.names("/sys").await, ["devices"]);
    assert_eq!(t.names("/proc/sys/kernel").await, ["hostname", "osrelease", "ostype", "pid_max", "version"]);
    assert!(t.names("/sys/devices/system/cpu").await.contains(&"cpu3".to_string()));
    assert_eq!(t.kind("/sys/devices/system/cpu/cpu0").await.0, NodeKind::Dir);
    err!(t.fd(t.d, "/sys/devices/system/cpu/cpu4", R), ENOENT);
    err!(t.fd(t.d, "/sys/devices/system/cpu/online/x", R), ENOENT);
    // The environment: of the processes of one's own terminal.
    assert!(t.whole(c, "/proc/self/environ").await.unwrap().split('\0').any(|v| v == "A=b c"));
    let other = t.spawn(&["/bin/cat"], |_| {}).await.unwrap();
    err!(t.whole(other, &format!("/proc/{c}/environ")), EACCES);
    // The links of a process.
    for (name, to) in [("exe", "/usr/bin/cat"), ("cwd", "/"), ("root", "/")] { assert_eq!(t.c(Req::ProcLink { pid: c, name: name.into() }).await.unwrap().text().unwrap(), to); }
    err!(t.c(Req::ProcLink { pid: 4000, name: "exe".into() }), ENOENT);
    let Val::System(s) = t.c(Req::System).await.unwrap() else { panic!() };
    assert_eq!((s.machine.cores, s.memory, s.used, s.processes), (4, 8 << 30, 64 << 20, 3));
    assert_eq!(t.c(Req::Space).await.unwrap().span().unwrap(), ((1000u64 << 20) as f64, (900u64 << 20) as f64));
});

t!(a_program_computes_while_it_asks_for_nothing, |t| {
    let c = t.spawn(&["/bin/cat"], |_| {}).await.unwrap();
    let used = async |pid: Pid| t.k.call(pid, Req::Times).await.unwrap().span().unwrap();
    let state = async || t.whole(t.d, &format!("/proc/{c}/stat")).await.unwrap().split(' ').nth(2).unwrap().to_string();
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert_eq!(state().await, "R");
    let first = used(c).await.0;
    assert!((55.0..1000.0).contains(&first), "{first}");
    let mut reads = Box::pin(t.k.call(c, Req::Read { fd: 0, len: 1, at: None }));
    assert!(blocked(&mut reads).await);
    assert_eq!(state().await, "S");
    let ticks: Vec<u64> = t.whole(t.d, &format!("/proc/{c}/stat")).await.unwrap().split(' ').skip(13).take(1).map(|n| n.parse().unwrap()).collect();
    assert!(ticks[0] >= 5, "{ticks:?}");
    let before = used(c).await.0;
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let waited = used(c).await.0 - before;
    assert!(waited < 30.0, "{waited}");
    // One program at work for a moment is a little load, and the system has worked as long as it.
    let load: Vec<f64> = t.whole(t.d, "/proc/loadavg").await.unwrap().split(' ').take(3).map(|n| n.parse().unwrap()).collect();
    assert!(load.iter().all(|l| (0.0..0.1).contains(l)), "{load:?}");
    let cpu: Vec<u64> = t.whole(t.d, "/proc/stat").await.unwrap().lines().next().unwrap().split_whitespace().skip(1).map(|n| n.parse().unwrap()).collect();
    assert!(cpu[0] >= 5 && cpu[3] > cpu[0], "{cpu:?}");
    // What a child used goes to its parent, once that has been told of its end.
    assert_eq!(used(t.d).await.1, 0.0);
    t.c(Req::Kill { pid: c, signal: Signal::Term }).await.unwrap();
    t.c(Req::Wait { pid: c }).await.unwrap();
    assert!(used(t.d).await.1 >= first);
    // The same with the other way to wait, and looking alone takes nothing.
    let c = t.spawn(&["/bin/cat"], |_| {}).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    t.c(Req::Kill { pid: c, signal: Signal::Term }).await.unwrap();
    let before = used(t.d).await.1;
    let wait = |peek| t.c(Req::WaitFor { who: Who::Pid(c), block: true, stopped: false, continued: false, peek });
    wait(true).await.unwrap();
    assert_eq!(used(t.d).await.1, before);
    wait(false).await.unwrap();
    assert!(used(t.d).await.1 >= before + 25.0);
});

t!(memory_of_a_process, |t| {
    let c = t.spawn(&["/bin/cat"], |_| {}).await.unwrap();
    t.k.note_memory(c, 0x20_0000);
    // A program's memory is one piece, which it may read and write. As on Linux its file is there, where programs look for themselves.
    let maps = t.whole(t.d, &format!("/proc/{c}/maps")).await.unwrap();
    let exe = t.c(Req::ProcLink { pid: c, name: "exe".into() }).await.unwrap().text().unwrap(); let file = t.c(Req::Stat { at: exe.as_str().into() }).await.unwrap().stat().unwrap();
    let lines: Vec<Vec<&str>> = maps.lines().map(|l| l.split_whitespace().collect()).collect();
    assert_eq!(lines[0], ["00000000-00010000", "r-xp", "00000000", "00:01", &file.ino.to_string(), &exe], "{maps}");
    assert_eq!((lines.len(), &lines[1][1..]), (2, &["rw-p", "00000000", "00:00", "0"][..]), "{maps}");
    let (from, to) = lines[1][0].split_once('-').unwrap();
    assert_eq!(from, "00010000");
    let kb = t.whole(t.d, &format!("/proc/{c}/status")).await.unwrap().lines().find_map(|l| l.strip_prefix("VmSize:\t")?.strip_suffix(" kB")?.parse::<u64>().ok()).unwrap();
    assert_eq!(u64::from_str_radix(to, 16).unwrap(), kb * 1024);
});

t!(sockets_in_proc, |t| {
    let of = async |name: &str| t.whole(t.d, &format!("/proc/net/{name}")).await.unwrap().lines().skip(1).map(|l| l.split_whitespace().map(String::from).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(t.names("/proc/net").await, ["dev", "route", "tcp", "tcp6", "udp", "udp6", "unix"]);
    for n in ["tcp", "tcp6", "udp", "udp6", "unix", "route"] { assert!(of(n).await.is_empty(), "{n}"); }
    let new = async |unnamed: &str| t.c(Req::Socket { unnamed: unnamed.into() }).await.unwrap().num().unwrap() as Fd;
    let l = new("0.0.0.0:0").await;
    t.c(Req::Bind { fd: l, name: "127.0.0.1:8080".into() }).await.unwrap();
    t.c(Req::Listen { fd: l, backlog: 5 }).await.unwrap();
    // Address and port in hexadecimal, the address in the order of the processor; 0A listens and 01 is connected.
    let tcp = of("tcp").await;
    assert_eq!((tcp.len(), &*tcp[0][0], &*tcp[0][1], &*tcp[0][2], &*tcp[0][3], &*tcp[0][7]), (1, "0:", "0100007F:1F90", "00000000:0000", "0A", "1000"), "{tcp:?}");
    let c = new("0.0.0.0:0").await;
    t.c(Req::Connect { fd: c, name: "127.0.0.1:8080".into() }).await.unwrap();
    assert!(of("tcp").await.iter().any(|f| f[2] == "0100007F:1F90" && f[3] == "01"));
    let six = new("[::]:0").await;
    t.c(Req::Bind { fd: six, name: "[::1]:9".into() }).await.unwrap();
    t.c(Req::Listen { fd: six, backlog: 5 }).await.unwrap();
    assert_eq!(of("tcp6").await[0][1], "00000000000000000000000001000000:0009");
    let u = new("").await;
    t.c(Req::Bind { fd: u, name: "/tmp/a socket".into() }).await.unwrap();
    t.c(Req::Listen { fd: u, backlog: 5 }).await.unwrap();
    let unix = t.whole(t.d, "/proc/net/unix").await.unwrap();
    assert!(unix.lines().nth(1).unwrap().ends_with(" /tmp/a socket") && unix.contains(" 00010000 0001 01 "), "{unix}");
    assert!(t.whole(t.d, "/proc/self/net/dev").await.unwrap().contains("\n    lo:"));
});

t!(shared_memory_is_a_folder, |t| {
    for d in ["/var", "/var/state", "/dev/shm"] { t.c(Req::Mkdir { at: d.into() }).await.unwrap(); }
    assert!(t.names("/tmp").await.is_empty(), "nobody finds something in /tmp that they did not put there");
    assert!(t.names("/dev").await.contains(&"shm".to_string()));
    let fd = t.fd(t.d, "/dev/shm/a", OpenFlags { write: true, create: true, ..R }).await.unwrap();
    t.c(Req::Write { fd, data: b"x".to_vec(), at: None }).await.unwrap();
    assert_eq!(t.names("/dev/shm").await, ["a"]);
    assert_eq!(t.kind("/dev/shm").await.0, NodeKind::Dir);
    t.c(Req::Unlink { at: "/dev/shm/a".into() }).await.unwrap();
    assert!(t.names("/dev/shm").await.is_empty());
});
