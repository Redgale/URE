//! Servers that start when a program first asks for them, as systemd does it with its sockets.
use super::{Kernel, Proc, calls::absolute, socket::Socket};
use std::{collections::BTreeMap, rc::Rc};
use usi::{Code, Fd, OpenFlags, Pid, Req, Result, SpawnArgs};

/// The display of X11 (ADR 0044). It ends a minute after the last program that uses it.
const DISPLAY: (&str, &[&str], &str) = ("/tmp/.X11-unix/X0", &["/usr/bin/Xure", ":0", "-ac", "-nolisten", "tcp", "-dumbSched", "-terminate", "60"], "/tmp/.X0.log");

fn missing(r: &Result<()>) -> bool { r.as_ref().is_err_and(|e| matches!(e.code, Code::ENOENT | Code::ECONNREFUSED)) }

impl Kernel {
    /// Connects to a socket of this computer. If nobody listens there who could, that server is started first.
    pub(super) async fn connect_here(&self, p: &Proc, s: &Rc<Socket>, name: &str, wait: bool) -> Result<()> {
        let r = s.connect(name, wait).await;
        let (at, command, log) = DISPLAY;
        if !missing(&r) || absolute(&p.cwd.borrow(), name.strip_prefix('@').unwrap_or(name)) != at { return r; }
        let Some(server) = self.serve(at, command, log).await else { return r };
        // It listens at two names, and at one of them first.
        loop {
            let seen = self.demand.changed.count();
            let r = s.connect(name, wait).await;
            if !missing(&r) || !self.proc(server).is_some_and(|p| p.alive()) { return r; }
            self.demand.changed.until(|| (self.demand.changed.count() != seen).then_some(())).await;
        }
    }
    /// The server that listens there, or will.
    async fn serve(&self, at: &'static str, command: &[&str], log: &str) -> Option<Pid> {
        // Two programs may ask at the same time.
        let _turn = self.demand.turn.lock().await;
        let known = self.demand.servers.borrow().get(at).copied();
        if let Some(pid) = known.filter(|pid| self.proc(*pid).is_some_and(|p| p.alive())) { return Some(pid); }
        self.vfs.stat(command[0]).await.ok()?;
        let root = self.procs.borrow().values().find(|p| p.ppid == 0).cloned()?;
        let open = async |at: &str, f| {
            let fd = Box::pin(self.call(root.pid, Req::Open { at: at.into(), flags: f })).await.ok()?.num().ok()? as Fd;
            root.fds.borrow_mut().remove(&fd)
        };
        let nothing = open("/dev/null", OpenFlags { read: true, ..OpenFlags::default() }).await?;
        let log = open(log, OpenFlags { write: true, create: true, truncate: true, ..OpenFlags::default() }).await?;
        let args = SpawnArgs { argv: command.iter().map(|s| s.to_string()).collect(), env: Some(vec![("PATH".into(), "/usr/bin:/bin".into()), ("HOME".into(), "/".into())]), cwd: Some("/".into()), ..SpawnArgs::default() };
        let pid = Box::pin(self.spawn(&root, args, BTreeMap::from([(0, nothing), (1, log.clone()), (2, log)]))).await.ok()?;
        self.demand.servers.borrow_mut().insert(at, pid);
        Some(pid)
    }
}
#[derive(Default)]
pub struct Demand { servers: std::cell::RefCell<BTreeMap<&'static str, Pid>>, turn: futures::lock::Mutex<()>, /** Somebody listens now, or a program has ended. */ pub changed: super::wait::Waiters }
