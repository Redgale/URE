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
    // One file system, the user's folder, as the JDK's file stores look it up.
    assert_eq!(t.whole(t.d, "/proc/mounts").await.unwrap(), "ure / ure rw 0 0\n");
    assert_eq!(t.whole(c, "/proc/self/mounts").await.unwrap(), "ure / ure rw 0 0\n");
    let up = t.whole(t.d, "/proc/uptime").await.unwrap();
    assert!(up.ends_with('\n') && up.split(' ').count() == 2, "{up}");
    // Like Linux these files have no size, and the directories list what there is.
    assert_eq!(t.kind("/proc").await.0, NodeKind::Dir);
    assert_eq!(t.kind(&format!("/proc/{c}")).await.0, NodeKind::Dir);
    assert_eq!(t.kind(&format!("/proc/{c}/stat")).await, (NodeKind::File, 0));
    let top = t.names("/proc").await;
    for n in [c.to_string(), t.d.to_string(), "self".into(), "stat".into(), "uptime".into(), "mounts".into()] { assert!(top.contains(&n), "{n} in {top:?}"); }
    assert_eq!(t.names(&format!("/proc/{c}")).await, ["cmdline", "comm", "fd", "mounts", "stat", "status"]);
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
