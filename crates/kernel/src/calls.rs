//! The system calls themselves.
use super::*;
use exec::Program;
use socket::{Datagram, Socket};
use crate::inotify;
use futures::{FutureExt, pin_mut, select_biased};
use std::future::{Future, poll_fn};
use std::task::Poll;
use usi::{At, FdInfo, FdKind, NodeKind, OpenFlags, Want, Whence};

pub(super) const MAX_FDS: u32 = 1024;
/// How far programs may raise that, as Linux has it by itself.
const MOST_FDS: u32 = 4096;
/// Programs and threads running at once. Every WASM memory reserves gigabytes of address space, of which browsers allow
/// about a terabyte: Chrome 158 fails at the 62nd program.
const MAX_WORKERS: u32 = 56;
const MAX_WINDOWS: usize = 16;
const PIPE_SIZE: usize = 64 << 10;

/// How programs learn where they start. They get exactly the environment they were given, except that those of earlier versions also find $PWD.
pub(super) fn working_directory(env: &mut Vec<(String, String)>, cwd: &str, info: &ModuleInfo) {
    // What a program for Linux is given may name the way through a link.
    if info.linux { return; }
    let had_pwd = env.iter().any(|(k, _)| k == "PWD");
    env.retain(|(k, _)| k != "PWD" && k != "URE_CWD");
    if had_pwd || info.enters_cwd && !info.hides_cwd { env.push(("PWD".into(), cwd.into())); }
    if info.hides_cwd { env.push(("URE_CWD".into(), cwd.into())); }
}
/// Where Linux keeps memory that programs share by name.
pub(super) const SHM: &str = "/var/state/shm";
/// As on Linux today, `/bin` is another name for `/usr/bin`. `/dev/shm` is a folder in `/var/state`.
pub(super) fn usr(path: String) -> String { if let Some(rest) = path.strip_prefix("/dev/shm").filter(|r| r.is_empty() || r.starts_with('/')) { format!("{SHM}{rest}") } else if path == "/bin" || path.starts_with("/bin/") { format!("/usr{path}") } else { path } }
pub(super) fn absolute(cwd: &str, path: &str) -> String { if path.starts_with('/') { path.into() } else { format!("{}/{path}", cwd.trim_end_matches('/')) } }
fn device(path: &str) -> Option<File> { match path { "/dev/null" => Some(File::Null), "/dev/zero" => Some(File::Zero), "/dev/full" => Some(File::Full), "/dev/random" => Some(File::Random(8)), "/dev/urandom" => Some(File::Random(9)), _ => None } }
fn is_device(path: &str) -> bool { path == "/dev/ptmx" || path == clipboard::PATH || path == dsp::PATH || device(path).is_some() }

/// Links in `/dev`, as Linux has them.
fn device_link(path: &str) -> Option<&'static str> { Some(match path { "/dev/fd" => "/proc/self/fd", "/dev/stdin" => "/proc/self/fd/0", "/dev/stdout" => "/proc/self/fd/1", "/dev/stderr" => "/proc/self/fd/2", _ => return None }) }
fn sound(p: &Proc, fd: Fd) -> Result<Rc<Sound>> { match &p.fd(fd)?.file { File::Sound(s) => Ok(s.clone()), _ => Err(Error::new(Code::EINVAL, "not a sound")) } }
fn window(p: &Proc, fd: Fd) -> Result<Rc<Window>> { match &p.fd(fd)?.file { File::Window(w) => Ok(w.clone()), _ => Err(Error::new(Code::EINVAL, "not a window")) } }

/// Which place a path means when its last name is a symbolic link: what that leads to, or the link itself.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Last { Follow, /** What a slash behind the name still follows. */ Look, Itself }
/// A resolved path. `must_be_dir` records a trailing slash.
#[derive(Clone)]
pub(super) struct Place { pub path: String, must_be_dir: bool }

/// Numbers of limits, as Linux has them.
const FSIZE: u32 = 1;
const NPROC: u32 = 6;
pub(super) const NOFILE: u32 = 7;
impl Proc {
    /// A limit now, and the most it may be.
    pub(super) fn limit(&self, what: u32) -> Result<(u64, u64)> {
        if let Some(l) = self.limits.borrow().get(&what) { return Ok(*l); }
        // The stack, core files, and priorities.
        Ok(match what { NOFILE => (MAX_FDS as u64, MOST_FDS as u64), 3 => (8 << 20, u64::MAX), 4 => (0, u64::MAX), NPROC => (MAX_WORKERS as u64, MAX_WORKERS as u64), 13 | 14 => (0, 0), 0..=15 => (u64::MAX, u64::MAX), _ => return Err(Code::EINVAL.into()) })
    }
    /// How much a program may be given at its start, as on Linux.
    pub(super) fn may_pass(&self, argv: &[String], env: &[(String, String)]) -> Result<()> {
        // URE's small shell hands its state to a part of itself in this way, where others fork.
        if self.ppid == 0 || env.iter().any(|(k, _)| k == "URE_SHELL_STATE") { return Ok(()); }
        let most = (self.limit(3)?.0 / 4).clamp(128 << 10, 6 << 20);
        let mut sizes = argv.iter().map(String::len).chain(env.iter().map(|(k, v)| k.len() + 1 + v.len())).map(|n| n as u64 + 1);
        let all = sizes.try_fold(0, |all, n| (n <= 128 << 10).then_some(all + n + 8));
        if all.is_some_and(|n| n <= most) { Ok(()) } else { Err(Code::E2BIG.into()) }
    }
    pub(super) fn set_limit(&self, what: u32, now: u64, most: u64) {
        if what == NOFILE { self.max_fds.set(now as u32); }
        self.limits.borrow_mut().insert(what, (now, most));
    }
    /// Which descriptor a path like `/dev/fd/3` means, if it is one.
    fn descriptor(&self, path: &str) -> Option<Result<Fd>> {
        let fd = match path { "/dev/stdin" => Some(0), "/dev/stdout" => Some(1), "/dev/stderr" => Some(2), p => p.strip_prefix("/dev/fd/").or(p.strip_prefix("/proc/self/fd/"))?.parse().ok() };
        Some(fd.filter(|fd| self.fds.borrow().contains_key(fd)).ok_or_else(|| Error::new(Code::ENOENT, path)))
    }
    pub(super) fn resolve(&self, vfs: &vfs::Vfs, at: &At, last: Last) -> Result<Place> {
        // As on Linux.
        if at.path.len() >= 4096 { return Err(Error::new(Code::ENAMETOOLONG, &*at.path)); }
        if at.path.is_empty() {
            return match at.dir.map(|fd| self.fd(fd)).transpose()?.as_deref().map(|d| &d.file) {
                Some(File::Node(n)) => n.path().map(|path| Place { path, must_be_dir: false }).ok_or(Code::ENOENT.into()),
                Some(File::Dir { path, .. }) => Ok(Place { path: path.borrow().clone(), must_be_dir: false }),
                Some(File::Spot(path)) => Ok(Place { path: path.clone(), must_be_dir: false }),
                _ => Err(Code::ENOENT.into()),
            };
        }
        let path = match at.dir {
            None => absolute(&self.cwd.borrow(), &at.path),
            // A link may still lead out of the folder. What the program may see decides `check`.
            // The folder where a program works, as WASI hands it over, is no border: `cc ../a.c`.
            Some(fd) => match &self.fd(fd)?.file { File::Dir { path, preopen } => { if preopen.as_deref() != Some(".") { path::beneath(&path.borrow(), &at.path)?; } absolute(&path.borrow(), &at.path) } _ => return Err(Code::ENOTDIR.into()) },
        };
        let must_be_dir = at.path.ends_with('/') || at.path.ends_with("/.");
        let (path, folder) = vfs.follow_to(&path, last == Last::Follow || last == Last::Look && must_be_dir, usr)?;
        let must_be_dir = must_be_dir || folder;
        if self.ppid != 0 && at.path.ends_with("/.") && vfs.mode(&path).is_some_and(|m| m & 0o100 == 0) { return Err(Error::new(Code::EACCES, path)); }
        if self.ppid != 0 && !vfs.reachable(&path) { return Err(Error::new(Code::EACCES, path)); }
        Ok(Place { path, must_be_dir })
    }
    /// Where that is if there are no links.
    fn plainly(&self, at: &At) -> Option<String> {
        let name = at.path.trim_start_matches("./");
        if name.is_empty() { return None; }
        match at.dir { None => Some(absolute(&self.cwd.borrow(), name)), Some(fd) => match &self.fd(fd).ok()?.file { File::Dir { path, .. } => Some(absolute(&path.borrow(), name)), _ => None } }
    }
    pub(super) fn add_fd(&self, d: Rc<Desc>) -> Result<Fd> { self.add_fd_above(0, d) }
    pub(super) fn add_fd_above(&self, least: Fd, d: Rc<Desc>) -> Result<Fd> {
        let mut fds = self.fds.borrow_mut();
        if least >= self.max_fds.get() { return Err(Code::EINVAL.into()); }
        let fd = (least..).find(|n| !fds.contains_key(n)).unwrap_or(0);
        if fd >= self.max_fds.get() { return Err(Code::EMFILE.into()); }
        fds.insert(fd, d);
        Ok(fd)
    }
}

impl Kernel {
    pub(super) fn desc(&self, file: File, flags: FdFlags, rights: (u64, u64)) -> Rc<Desc> { if let File::Tty(t) = &file { t.opened(); } Rc::new(Desc { file, pos: Cell::new(0), flags: Cell::new(flags), rights: Cell::new(rights), vfs: self.vfs.clone(), locks: self.locks.clone(), watchers: self.watchers.clone() }) }
    /// Programs and scripts expect the system's programs in `/usr/bin`, where one of the user's own comes first.
    async fn program(&self, path: String) -> String {
        let Some(n) = path.strip_prefix("/usr/bin/") else { return path };
        let ours = format!("/system/bin/{n}");
        // In a new folder GNU's `ls` may still be on its way, and nobody has to wait for it. But scripts for Bash need Bash.
        let missing = n != "sh" && self.vfs.on_its_way(&path) || self.vfs.look(&path).await.is_err();
        if missing && self.vfs.look(&ours).await.is_ok() { ours } else { path }
    }
    /// Resolves a path to something that is only looked at.
    /// Where `/proc/PID/exe`, `cwd` or `root` leads, and what comes behind it in the path.
    fn proc_link<'a>(&self, me: &Proc, path: &'a str) -> Option<(String, &'a str)> {
        let mut parts = path.strip_prefix("/proc/")?.splitn(3, '/');
        let (of, name, rest) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
        let q = self.proc(if of == "self" { me.pid } else { of.parse().ok()? }).filter(|q| self.listed(q))?;
        let to = match name { "exe" => q.exe.borrow().clone(), "cwd" => q.cwd.borrow().clone(), "root" => "/".into(), _ => return None };
        (!to.is_empty()).then_some((to, rest))
    }
    /// Whether the process may see or change what is at `path`. As on Linux, a folder that does not exist is missed before anybody asks who may write there.
    async fn check(&self, p: &Proc, path: &str, write: bool) -> Result<()> {
        let Err(e) = p.check(path, write) else { return Ok(()) };
        let mut up = path::dirname(path);
        if ["/.ure", "/dev", "/proc", "/sys"].iter().any(|d| path::within(up, d)) || self.vfs.look(up).await.is_ok() { return Err(e); }
        while up != "/" && self.vfs.look(up).await.is_err() { up = path::dirname(up); }
        Err(if up == "/" || p.allowed(up, false) { Error::new(Code::ENOENT, path) } else { e })
    }
    /// The way up (`a/../b`) leads only out of a folder that is there.
    pub(super) async fn goes_up(&self, p: &Proc, at: &At) -> Result<()> {
        let mut from = 0;
        while let Some(i) = at.path[from..].find("..").map(|i| from + i) {
            from = i + 2;
            let before = &at.path[..i];
            if !before.ends_with('/') || !matches!(at.path.as_bytes().get(from), None | Some(b'/')) || before.split('/').all(|s| matches!(s, "" | "." | "..")) { continue; }
            let Ok(w) = p.resolve(&self.vfs, &At { dir: at.dir, path: before.into() }, Last::Follow) else { continue };
            if !p.allowed(&w.path, false) || self.proc_node(p, &w.path).is_some() || self.proc_link(p, &w.path).is_some() { continue; }
            if self.vfs.look(&w.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, &*at.path)); }
        }
        Ok(())
    }
    async fn existing(&self, p: &Proc, at: &At, last: Last) -> Result<Place> {
        let mut w = p.resolve(&self.vfs, at, last)?;
        if let Some((to, rest)) = self.proc_link(p, &w.path) && (last == Last::Follow || w.must_be_dir || !rest.is_empty()) { w.path = self.vfs.follow(&format!("{to}/{rest}"), last == Last::Follow, usr)?; }
        if w.path.match_indices('/').any(|(i, _)| is_device(&w.path[..i])) { return Err(Error::new(Code::ENOTDIR, w.path)); } w.path = self.program(w.path).await; Ok(w) }
    pub(super) async fn interruptible<T>(&self, p: &Proc, f: impl Future<Output = T>) -> Result<T> {
        let f = f.fuse();
        let dead = p.changed.until(|| (!p.alive()).then_some(())).fuse();
        pin_mut!(f, dead);
        let key = self.key.get();
        let signalled = p.changed.until(|| (p.signals.waiting() || p.keys.borrow().get(&key) == Some(&true)).then_some(())).fuse();
        pin_mut!(signalled);
        // A call that need not wait completes although a signal has arrived.
        select_biased! { _ = dead => Err(Code::EINTR.into()), v = f => Ok(v), _ = signalled => Err(Code::EINTR.into()) }
    }

    pub(super) async fn dispatch(&self, p: &Rc<Proc>, req: Req, attached: Option<Box<dyn Any>>) -> Reply {
        let v = &self.vfs;
        match req {
            Req::Version => Ok(Val::Version(usi::VERSION.0, usi::VERSION.1)),
            Req::Open { at, flags } => self.open(p, at, flags, Last::Follow).await,
            Req::LinkOpen { at, flags } => self.open(p, at, flags, Last::Look).await,
            Req::OpenAhead { at, flags, follow } => {
                let fd = self.open(p, at, flags, if follow { Last::Follow } else { Last::Look }).await?.num()? as Fd;
                let d = p.fd(fd)?;
                // Not what another descriptor stands for too: that has a position already.
                let File::Node(n) = &d.file else { return Ok(Val::Opened { fd, info: None, data: None }) };
                if !flags.read || flags.write || Rc::strong_count(&d) != 2 { return Ok(Val::Opened { fd, info: None, data: None }); }
                // What goes wrong here is told to who reads.
                // Who wants to hear that it is read must hear it when it is.
                let heard = n.path().is_some_and(|p| self.watchers.wanted(&p, inotify::ACCESS));
                let data = if n.size() <= usi::AHEAD_MAX && !heard { v.read(n, 0, usi::AHEAD_MAX as usize + 1).await.ok() } else { None };
                Ok(Val::Opened { fd, info: Some(self.fd_info(p, fd).await?.fd_info()?), data })
            }
            Req::After { before, req } => {
                for r in before { Box::pin(self.dispatch(p, r, None)).await.ok(); }
                if !p.alive() { return Err(Code::ESRCH.into()); }
                Box::pin(self.dispatch(p, *req, attached)).await
            }
            Req::Told { what } => { for r in what { Box::pin(self.dispatch(p, r, None)).await.ok(); } Ok(Val::Unit) }
            Req::Close { fd } => { p.close_on_exec.borrow_mut().remove(&fd); let d = p.fds.borrow_mut().remove(&fd).ok_or(Code::EBADF)?; self.closed(p, &d); Ok(Val::Unit) }
            Req::Read { fd, len, at } => self.read(p, fd, (len as usize).min(usi::MAX_IO), at).await.map(Val::Data),
            Req::Comm { to, argv } => {
                if let Some(a) = argv { *p.argv.borrow_mut() = a; }
                if let Some(n) = to { *p.name.borrow_mut() = Some(n.chars().take(15).collect()); } Ok(Val::Text(procfs::comm(p))) }
            Req::ReadOn { fd, len, more } => {
                let d = p.fd(fd)?;
                let len = (len as usize).min(usi::MAX_IO);
                // Who wants to hear that it is read must hear it when it is.
                let runs = matches!(&d.file, File::Node(n) if !n.path().is_some_and(|p| self.watchers.wanted(&p, inotify::ACCESS)));
                if !runs { return self.read(p, fd, len, None).await.map(Val::Data); }
                let from = d.pos.get();
                let data = self.read(p, fd, (len + more as usize).min(usi::MAX_IO), None).await?;
                let at = from + data.len().min(len) as u64;
                d.pos.set(at);
                Ok(Val::Ran { data, at })
            }
            Req::Write { fd, data, at } => self.write(p, fd, &data, at).await,
            Req::Seek { fd, offset, whence } => {
                let d = p.fd(fd)?;
                if matches!(d.file, File::Null | File::Zero | File::Full) { return Ok(Val::Num(0)); }
                let base = match (&d.file, whence) {
                    (File::Node(_) | File::Made(_) | File::Clipboard(_), Whence::Set) => 0,
                    (File::Node(_) | File::Made(_), Whence::Cur) => d.pos.get(),
                    (File::Node(n), Whence::End) => n.size(),
                    // Linux cannot tell where the end of a made file is either.
                    (File::Made(_), Whence::End) => return Err(Code::EINVAL.into()),
                    (File::Dir { .. }, _) => return Err(Code::EBADF.into()),
                    _ => return Err(Code::ESPIPE.into()),
                };
                let to = base.checked_add_signed(offset).filter(|t| *t <= i64::MAX as u64).ok_or(Code::EINVAL)?;
                d.pos.set(to);
                Ok(Val::Num(to))
            }
            Req::FdInfo { fd } => self.fd_info(p, fd).await,
            Req::SetFdFlags { fd, append, nonblock } => { let d = p.fd(fd)?; d.flags.set(FdFlags { append, nonblock, ..d.flags.get() }); Ok(Val::Unit) }
            Req::SetRights { fd, rights } => { let d = p.fd(fd)?; let mut f = d.flags.get(); f.read &= rights.0 & usi::RIGHT_READ != 0; f.write &= rights.0 & usi::RIGHT_WRITE != 0; d.flags.set(f); d.rights.set(rights); Ok(Val::Unit) }
            Req::Splice { from, from_at, to, to_at, len, now } => self.splice(p, (from, from_at), (to, to_at), (len as usize).min(usi::MAX_IO), now).await.map(|n| Val::Num(n as u64)),
            Req::Truncate { fd, size } => { let d = p.fd(fd)?; match &d.file { File::Node(n) if d.flags.get().write => { if size > n.size() { self.room_in_file(p, size - 1)?; } v.truncate(n, size).await?; if let Some(p) = n.path() { self.watchers.tell(&p, inotify::MODIFY); } Ok(Val::Unit) } _ => Err(Code::EINVAL.into()) } }
            Req::Sync { fd: None } => unit(v.sync().await),
            Req::Sync { fd: Some(fd) } => match &p.fd(fd)?.file { File::Node(n) => unit(v.sync_node(n).await), File::Dir { .. } => Ok(Val::Unit), _ => Err(Code::EINVAL.into()) },
            Req::Renumber { from, to } => { let d = p.fd(from)?; p.fd(to)?; if from != to { let old = { let mut f = p.fds.borrow_mut(); f.remove(&from); f.insert(to, d) }; let mut c = p.close_on_exec.borrow_mut(); c.remove(&to); if c.remove(&from) { c.insert(to); } drop(c); if let Some(o) = old { self.closed(p, &o); } } Ok(Val::Unit) }
            Req::Poll { subs, timeout_ms } => self.poll(p, subs, timeout_ms).await,
            Req::AwaitSignal => self.poll(p, vec![], None).await,
            // `call_with` has done it.
            Req::Idle(_) => Ok(Val::Unit),
            Req::Stat { at } => { let w = self.existing(p, &at, Last::Follow).await?; self.look(p, w, true).await.map(Val::Stat) }
            Req::LinkStat { at } => { let w = self.existing(p, &at, Last::Look).await?; self.look(p, w, false).await.map(Val::Stat) }
            Req::Look { at, follow } => {
                let since = v.lasting().map(|c| self.seen(c));
                let w = self.existing(p, &at, if follow { Last::Follow } else { Last::Look }).await?;
                // A link may lead elsewhere for others, and what `/dev` and `/proc` show changes by itself.
                let plain = p.plainly(&at).is_some_and(|path| path == w.path) && v.link(&w.path).is_none() && !is_device(&w.path) && !["/dev", "/proc"].iter().any(|d| vfs::path::within(&w.path, d));
                let found = self.look(p, w, follow).await;
                if let Err(e) = &found && e.code != Code::ENOENT { return Err(e.clone()); }
                Ok(Val::Looked { found, since: since.filter(|_| plain) })
            }
            Req::Readdir { fd } => match &p.fd(fd)?.file { File::Dir { path, .. } if let Some(n) = self.proc_node(p, &path.borrow()) => Ok(Val::Entries(self.proc_list(&n?)?)), File::Dir { path, .. } => { let path = &path.borrow().clone(); p.check(path, false)?; if p.ppid == 0 { v.readdir(path).await } else { v.look_in(path).await }.map(Val::Entries) } _ => Err(Code::ENOTDIR.into()) },
            Req::Mkdir { at } => Box::pin(self.dispatch(p, Req::MakeDir { at, mode: 0o777 }, None)).await,
            Req::MakePipe { at, mode } => {
                let at = self.new_file(p, &at).await?;
                v.make_pipe(&at, mode & !p.umask.get()).await?; self.watchers.tell(&at, inotify::CREATE); Ok(Val::Unit)
            }
            Req::MakeSocket { at, mode } => { let at = self.new_file(p, &at).await?; v.make_socket(&at, mode & !p.umask.get()).await?; self.watchers.tell(&at, inotify::CREATE); Ok(Val::Unit) }
            Req::Name { from, to, follow } => {
                let a = self.existing(p, &from, if follow { Last::Follow } else { Last::Look }).await?;
                let a = match p.descriptor(&a.path) { Some(fd) => match &p.fd(fd?)?.file { File::Node(n) => n.path().ok_or(Code::ENOENT)?, _ => return Err(Code::EXDEV.into()) }, None => { if self.look(p, a.clone(), false).await?.kind == NodeKind::Dir { return Err(Error::new(Code::EPERM, a.path)); } a.path } };
                if is_device(&a) || self.proc_node(p, &a).is_some() { return Err(Error::new(Code::EXDEV, a)); }
                self.check(p, &a, true).await?;
                let b = self.new_file(p, &to).await?;
                if v.look(&b).await.is_ok() { return Err(Error::new(Code::EEXIST, b)); }
                v.name(&a, &b).await?; self.watchers.tell(&a, inotify::ATTRIB); self.watchers.tell(&b, inotify::CREATE); Ok(Val::Unit)
            }
            Req::Umask { to } => { let was = p.umask.get(); if let Some(m) = to { p.umask.set(m & 0o777); } Ok(Val::Num(was as u64)) }
            Req::Chmod { at, mode } => {
                if let (Some(fd), "") = (at.dir, at.path.as_str()) && let File::Node(n) = &p.fd(fd)?.file && v.set_mode_of_unlinked(n, mode) { return Ok(Val::Unit); }
                if let (Some(fd), "") = (at.dir, at.path.as_str()) && let f @ (File::Tty(_) | File::Screen(_)) = &p.fd(fd)?.file { if let File::Tty(t) = f { t.rights.set(mode & 0o7777); } return Ok(Val::Unit); }
                let w = p.resolve(v, &at, Last::Follow)?;
                if let Some(t) = self.numbered(p, &w.path) { t.rights.set(mode & 0o7777); return Ok(Val::Unit); }
                if is_device(&w.path) || w.path == "/dev/tty" { return Err(Error::new(Code::EPERM, w.path)); }
                self.check(p, &w.path, true).await?;
                if w.must_be_dir && v.stat(&w.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); }
                v.set_mode(&w.path, mode).await?; self.watchers.tell(&w.path, inotify::ATTRIB); Ok(Val::Unit)
            }
            Req::MakeDir { at, mode } => { let w = self.new_place(p, &at).await?; v.make_dir(&w.path, Some(mode & !p.umask.get())).await?; v.save_links().await?; self.watchers.tell(&w.path, inotify::CREATE | inotify::ISDIR); Ok(Val::Unit) }
            Req::Rmdir { at } if p.ppid != 0 && matches!(at.path.trim_end_matches('/').rsplit('/').next(), Some("." | "..")) => {
                let w = self.existing(p, &at, Last::Follow).await?; v.look(&w.path).await?;
                Err(Error::new(if at.path.trim_end_matches('/').ends_with("..") { Code::ENOTEMPTY } else { Code::EINVAL }, w.path))
            }
            Req::Rmdir { at } => { let w = p.resolve(v, &at, Last::Itself)?; self.check(p, &w.path, true).await?; self.may_remove(p, &w.path).await?; v.rmdir(&w.path).await?; v.save_links().await?; self.watchers.gone(&w.path, true); Ok(Val::Unit) }
            Req::Unlink { at } => { let w = p.resolve(v, &at, Last::Itself)?; self.check(p, &w.path, true).await?; self.may_remove(p, &w.path).await?; if w.must_be_dir && v.stat(&w.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); } let socket = v.is_socket(&w.path); v.unlink(&w.path).await?; if socket { self.sockets.removed(&w.path); } v.save_links().await?; self.watchers.gone(&w.path, false); Ok(Val::Unit) }
            Req::Rename { from, to } => {
                let (a, b) = (p.resolve(v, &from, Last::Itself)?, p.resolve(v, &to, Last::Itself)?);
                if p.ppid != 0 && [&from, &to].iter().any(|a| matches!(a.path.trim_end_matches('/').rsplit('/').next(), Some("." | ".."))) { return Err(Error::new(Code::EBUSY, a.path)); }
                self.check(p, &a.path, true).await?; self.check(p, &b.path, true).await?; self.may_remove(p, &a.path).await?; if self.fixed(p, &b.path) { return Err(Error::new(Code::EACCES, b.path)); }
                if (a.must_be_dir || b.must_be_dir) && v.stat(&a.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, a.path)); }
                let dir = v.stat(&a.path).await.is_ok_and(|s| s.kind == NodeKind::Dir);
                v.rename(&a.path, &b.path).await?;
                if a.path != b.path { self.sockets.moved(&a.path, &b.path); if dir { self.moved(&a.path, &b.path); } }
                self.watchers.renamed(&a.path, &b.path, dir);
                Ok(Val::Unit)
            }
            Req::SetTimes { at, mtime_ms, atime_ms, follow } => { let w = p.resolve(v, &at, if follow { Last::Follow } else { Last::Look })?; self.check(p, &w.path, true).await?; self.folder_if_said(&w).await?; v.set_times(&w.path, mtime_ms, atime_ms).await?; self.watchers.tell(&w.path, inotify::ATTRIB); Ok(Val::Unit) }
            Req::LinkMake { target, at } => { let at = self.new_file(p, &at).await?; v.symlink(&target, &at).await?; self.watchers.tell(&at, inotify::CREATE); Ok(Val::Unit) }
            Req::LinkRead { at } => {
                let w = self.existing(p, &at, Last::Look).await?;
                if let Some(to) = device_link(&w.path).map(String::from).or_else(|| self.proc_link(p, &w.path).map(|l| l.0)) { return Ok(Val::Text(to)); }
                if is_device(&w.path) || self.proc_node(p, &w.path).is_some() || p.descriptor(&w.path).is_some() { return Err(Error::new(Code::EINVAL, w.path)); }
                self.check(p, &w.path, false).await?;
                match v.link(&w.path) { Some(to) => Ok(Val::Text(to)), None => { let dir = v.look(&w.path).await?.kind == NodeKind::Dir; Err(Error::new(if w.must_be_dir && !dir { Code::ENOTDIR } else { Code::EINVAL }, w.path)) } }
            }
            Req::Chdir { path } => { let at = At { dir: None, path }; if p.ppid != 0 && at.path.contains("..") { self.goes_up(p, &at).await?; } let w = p.resolve(v, &at, Last::Follow)?; if let Some(n) = self.proc_node(p, &w.path) { let n = n?; if !n.is_dir() { return Err(Error::new(Code::ENOTDIR, w.path)); } *p.cwd.borrow_mut() = n.path(); return Ok(Val::Unit); } self.check(p, &w.path, false).await?; if v.stat(&w.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); } self.may(p, &w.path, 1).await?; *p.cwd.borrow_mut() = w.path; Ok(Val::Unit) }
            Req::Getcwd => {
                let cwd = p.cwd.borrow().clone();
                // It may have been removed.
                match v.look(&cwd).await { Err(e) if e.code == Code::ENOENT && self.proc_node(p, &cwd).is_none() => Err(e), _ => Ok(Val::Text(cwd)) }
            }
            Req::Pipe => {
                let pipe = Pipe::new(PIPE_SIZE);
                let r = p.add_fd(self.desc(File::PipeRead(pipe.clone()), FdFlags { read: true, ..FdFlags::default() }, (0, 0)))?;
                Ok(Val::Fds(r, p.add_fd(self.desc(File::PipeWrite(pipe), FdFlags { write: true, ..FdFlags::default() }, (0, 0)))?))
            }
            Req::EventFd { count, semaphore } => {
                if count == u64::MAX { return Err(Code::EINVAL.into()); }
                Ok(Val::Num(p.add_fd(self.desc(File::Event(Event::new(count, semaphore)), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0)))? as u64))
            }
            Req::SocketPair => {
                let (a, b) = Socket::pair(&self.sockets, false); for s in [&a, &b] { crate::socket::meets(&s.options, p.pid); }
                let a = p.add_fd(self.socket(a))?;
                Ok(Val::Fds(a, p.add_fd(self.socket(b))?))
            }
            Req::Packets { pair: true } => { let (a, b) = Socket::pair(&self.sockets, true); for s in [&a, &b] { crate::socket::meets(&s.options, p.pid); } let a = p.add_fd(self.socket(a))?; Ok(Val::Fds(a, p.add_fd(self.socket(b))?)) }
            Req::Packets { pair: false } => { let s = Socket::new(&self.sockets, String::new()); s.packets.set(true); p.add_fd(self.socket(s)).map(|fd| Val::Num(fd as u64)) }
            Req::Socket { unnamed } => p.add_fd(self.socket(Socket::new(&self.sockets, unnamed))).map(|fd| Val::Num(fd as u64)),
            Req::Datagram { unnamed } => p.add_fd(self.desc(File::Datagram(Datagram::new(&self.sockets, unnamed)), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0))).map(|fd| Val::Num(fd as u64)),
            Req::Bind { fd, name } if let Some((d, _)) = p.datagram(fd)? => { let name = self.socket_name(p, name, Last::Itself).await?; unit(d.bind(&name)) }
            Req::Connect { fd, name } if let Some((d, _)) = p.datagram(fd)? => { crate::net::outside(&name)?; let name = self.may_send(p, name).await?; unit(d.connect(&name)) }
            Req::SocketName { fd, peer } if let Some((d, _)) = p.datagram(fd)? => d.name(peer).map(Val::Text),
            Req::Shutdown { fd, .. } if p.datagram(fd)?.is_some() => Ok(Val::Unit),
            Req::Peek { fd, len } if let Some((d, wait)) = p.datagram(fd)? => self.interruptible(p, d.receive(len as usize, true, wait)).await?.map(|(data, _)| Val::Data(data)),
            Req::WriteQuietly { fd, data } => self.write_to(p, fd, &data, None, true).await,
            Req::Watcher => { let d = self.desc(File::Watcher(self.watchers.open()), FdFlags { read: true, ..FdFlags::default() }, (0, 0)); Ok(Val::Num(p.add_fd(d)? as u64)) }
            Req::Watch { fd, at, mask, follow } => {
                let d = p.fd(fd)?;
                let File::Watcher(watcher) = &d.file else { return Err(Code::EINVAL.into()) };
                let w = self.existing(p, &at, if follow { Last::Follow } else { Last::Look }).await?;
                let dir = self.look(p, w.clone(), true).await?.kind == NodeKind::Dir;
                if mask & inotify::ONLYDIR != 0 && !dir { return Err(Error::new(Code::ENOTDIR, w.path)); }
                Ok(Val::Num(watcher.add(w.path, mask)? as u64))
            }
            Req::Unwatch { fd, watch } => match &p.fd(fd)?.file { File::Watcher(w) => unit(w.remove(watch)), _ => Err(Code::EINVAL.into()) },
            Req::TruncateAt { at, size } => {
                let w = p.resolve(v, &at, Last::Follow)?;
                self.check(p, &w.path, true).await?;
                self.folder_if_said(&w).await?;
                if v.pipe(&w.path).is_some() || v.is_socket(&w.path) { return Err(Error::new(Code::EINVAL, w.path)); }
                self.may(p, &w.path, 2).await?;
                let n = v.open(&w.path, OpenFlags { write: true, ..OpenFlags::default() }).await?;
                let r = match if size > n.size() { self.room_in_file(p, size - 1) } else { Ok(0) } { Ok(_) => v.truncate(&n, size).await, Err(e) => Err(e) };
                v.release(n);
                r?;
                self.watchers.tell(&w.path, inotify::MODIFY);
                Ok(Val::Unit)
            }
            Req::Epoll => { let d = self.desc(File::Epoll(Rc::default()), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0)); Ok(Val::Num(p.add_fd(d)? as u64)) }
            Req::EpollControl { fd, of, change } => { let (own, d) = (p.fd(fd)?, p.fd(of)?); let File::Epoll(e) = &own.file else { return Err(Code::EINVAL.into()) }; e.control(&own, of, &d, change).map(|_| Val::Unit) }
            Req::EpollWait { fd, most, timeout_ms } => {
                let d = p.fd(fd)?;
                let File::Epoll(e) = &d.file else { return Err(Code::EINVAL.into()) };
                if most == 0 { return Err(Code::EINVAL.into()); }
                let now = |e: &crate::watch::Epoll| e.events(self, most as usize, true);
                // The usual case of a busy loop needs no timer.
                let first = now(e);
                if !first.is_empty() || timeout_ms.is_some_and(|ms| ms <= 0.0) { return Ok(Val::Events(first)); }
                let timer = Rc::new((Cell::new(false), Waiters::default()));
                if let Some(ms) = timeout_ms { let t = timer.clone(); self.clock.after(ms, async move { t.0.set(true); t.1.wake(); }.boxed_local()); }
                let wait = poll_fn(|cx| {
                    let out = now(e);
                    if !out.is_empty() || timer.0.get() { return Poll::Ready(out); }
                    timer.1.add(cx.waker()); e.watch(cx);
                    Poll::Pending
                });
                self.interruptible(p, wait).await.map(Val::Events)
            }
            Req::Timer { since_start } => { let d = self.desc(File::Timer { timer: Rc::default(), since_start }, FdFlags { read: true, ..FdFlags::default() }, (0, 0)); Ok(Val::Num(p.add_fd(d)? as u64)) }
            Req::TimerSet { fd, to } => {
                let d = p.fd(fd)?;
                let File::Timer { timer, since_start } = &d.file else { return Err(Code::EINVAL.into()) };
                let now = self.clock.now_ms();
                let (left, interval) = timer.left(now);
                if let Some(t) = to {
                    let from = if !t.absolute { now } else if *since_start { self.booted_ms } else { 0.0 };
                    timer.set(&self.clock, (t.ms > 0.0).then_some(from + t.ms), t.interval_ms.max(0.0));
                }
                Ok(Val::Span(left, interval))
            }
            Req::SignalFd { fd: Some(fd), set } => { let d = p.fd(fd)?; let File::Signals(s) = &d.file else { return Err(Code::EINVAL.into()) }; s.set.set(set); p.changed.wake(); Ok(Val::Num(fd as u64)) }
            Req::SignalFd { fd: None, set } => { let of = self.proc(p.pid).map(|p| Rc::downgrade(&p)).ok_or(Code::ESRCH)?; let d = self.desc(File::Signals(crate::watch::SignalFd { set: Cell::new(set), of }), FdFlags { read: true, ..FdFlags::default() }, (0, 0)); Ok(Val::Num(p.add_fd(d)? as u64)) }
            Req::SendTo { fd, to, data } => match p.datagram(fd)? {
                Some((d, wait)) => { let to = match to { Some(t) => Some(self.may_send(p, t).await?), None => None }; self.interruptible(p, self.send_datagram(p, &d, to.as_deref(), &data, wait)).await?.map(|n| Val::Num(n as u64)) }
                None if to.is_some() => Err(if p.socket(fd)?.0.pipes().is_ok() { Code::EISCONN } else { Code::ENOTCONN }.into()),
                None => self.write(p, fd, &data, None).await,
            },
            Req::OnlySix { fd, on } => { if let Some((d, _)) = p.datagram(fd)? { d.only_six.set(on); } else { p.socket(fd)?.0.only_six.set(on); } Ok(Val::Unit) }
            Req::Cuts { fd, on } => { if p.datagram(fd)?.is_none() { let s = p.socket(fd)?.0; s.cuts.set(on && !s.is_local()); } Ok(Val::Unit) }
            Req::SocketOption { fd, level, name, to } => {
                let of = |o: &RefCell<socket::Options>| {
                    let mut o = o.borrow_mut();
                    if let Some(to) = to { if to.len() > 256 || o.len() >= 64 && !o.contains_key(&(level, name)) { return Err(Code::ENOMEM.into()); } o.insert((level, name), to); }
                    Ok(Val::Data(o.get(&(level, name)).cloned().unwrap_or_default()))
                };
                if let Some((d, _)) = p.datagram(fd)? { of(&d.options) } else { let s = p.socket(fd)?.0; let r = of(&s.options); s.tell(); r }
            }
            Req::Share { fd, how } => { if let Some((d, _)) = p.datagram(fd)? { d.share.set(how); } else { p.socket(fd)?.0.share.set(how); } Ok(Val::Unit) }
            Req::DatagramPair => {
                let (a, b) = Datagram::pair(&self.sockets, self.next_pair.replace(self.next_pair.get() + 1))?;
                for s in [&a, &b] { crate::socket::meets(&s.options, p.pid); }
                let new = |s| self.desc(File::Datagram(s), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0));
                let a = p.add_fd(new(a))?;
                Ok(Val::Fds(a, p.add_fd(new(b))?))
            }
            Req::Pass { fd, to, data, fds, quiet } => {
                let fds = fds.into_iter().map(|fd| p.fd(fd)).collect::<Result<Vec<_>>>()?;
                if let Some((d, wait)) = p.datagram(fd)? {
                    let name = match &to { Some(t) => t.clone(), None => d.peer().ok_or(Code::ENOTCONN)? };
                    if !crate::socket::local(&name) { return Err(Code::EINVAL.into()); }
                    let name = if to.is_some() { self.may_send(p, name).await? } else { name };
                    loop { match d.pass(Some(&name), &data, &fds, p.pid) { Err(e) if e.code == Code::EAGAIN && wait => self.interruptible(p, d.room(Some(&name))).await?, r => return r.map(|n| Val::Num(n as u64)) } }
                }
                let (s, wait) = p.socket(fd)?;
                if to.is_some() { return Err(if s.pipes().is_ok() { Code::EISCONN } else { Code::ENOTCONN }.into()); }
                if !s.is_local() { return Err(Code::EINVAL.into()); }
                let (_, pipe) = s.pipes()?;
                loop {
                    match pipe.pass_now(&data, &fds, p.pid) {
                        Err(e) if e.code == Code::EAGAIN && wait => self.interruptible(p, pipe.room(data.len())).await?,
                        Err(e) => { if e.code == Code::EPIPE && p.ppid != 0 && !quiet { self.signal(p, Signal::Pipe); } return Err(e); }
                        Ok(n) => return Ok(Val::Num(n as u64)),
                    }
                }
            }
            Req::ReceiveWith { fd, len, most, cloexec } => {
                let ((from, data, mut came, by), asked) = if let Some((d, wait)) = p.datagram(fd)? { (self.interruptible(p, d.receive_passed(len as usize, false, wait)).await??, crate::socket::tells(&d.options)) } else {
                    let (s, wait) = p.socket(fd)?;
                    let (from, _) = self.interruptible(p, s.stream(wait)).await??;
                    if !wait && !from.readable() { return Err(Code::EAGAIN.into()); }
                    let asked = crate::socket::tells(&s.options);
                    let (data, came, by) = self.interruptible(p, from.read_passed((len as usize).min(usi::MAX_IO), asked)).await?;
                    ((String::new(), data, came, by), asked)
                };
                let mut lost = came.len() > most as usize;
                came.truncate(most as usize);
                let mut fds = vec![];
                for d in came { match p.add_fd(d) { Ok(fd) => fds.push(fd), Err(_) => { lost = true; break; } } }
                if cloexec { p.close_on_exec.borrow_mut().extend(&fds); }
                Ok(Val::Passed { data, from, fds, lost, by: asked.then_some(by) })
            }
            Req::ReceiveFrom { fd, len, peek } => match p.datagram(fd)? {
                Some((d, wait)) => self.interruptible(p, d.receive(len as usize, peek, wait)).await?.map(|(data, from)| Val::Received { data, from }),
                None => Box::pin(self.dispatch(p, if peek { Req::Peek { fd, len } } else { Req::Read { fd, len, at: None } }, None)).await.and_then(|v| Ok(Val::Received { data: v.data()?, from: String::new() })),
            },
            Req::Bind { fd, name } => { let name = self.socket_name(p, name, Last::Itself).await?; unit(p.socket(fd)?.0.bind(&name)) }
            Req::Listen { fd, backlog } => { let s = p.socket(fd)?.0; let r = s.listen(backlog); if r.is_ok() && s.is_local() { crate::socket::meets(&s.options, p.pid); } self.demand.changed.wake(); unit(r) }
            Req::Connect { fd, name } => { let (s, wait) = p.socket(fd)?; s.by.set(p.pid); let name = self.may_send(p, name).await?; unit(self.interruptible(p, self.connect(p, &s, &name, wait)).await?) }
            Req::SocketError { fd } => Ok(Val::Num(if let Some(d) = p.datagram(fd)? { if d.0.refused() { Code::ECONNREFUSED as u64 } else { 0 } } else { p.socket(fd)?.0.failed.take().map_or(0, |c| c as u64) })),
            Req::Accept { fd } => { let (s, wait) = p.socket(fd)?; let c = self.interruptible(p, s.accept(wait)).await??; p.add_fd(self.socket(c)).map(|fd| Val::Num(fd as u64)) }
            Req::SocketName { fd, peer } => p.socket(fd)?.0.name(peer).map(Val::Text),
            Req::Shutdown { fd, read, write } => unit(p.socket(fd)?.0.shutdown(read, write)),
            Req::Peek { fd, len } => {
                let (s, wait) = p.socket(fd)?;
                let (from, _) = self.interruptible(p, s.stream(wait)).await??;
                if !wait && !from.readable() { return Err(Code::EAGAIN.into()); }
                self.interruptible(p, from.peek((len as usize).min(usi::MAX_IO))).await.map(Val::Data)
            }
            Req::Spawn(args) => {
                let stdio = match args.stdio { Some([a, b, c]) => [p.fd(a)?, p.fd(b)?, p.fd(c)?], None => { let get = |fd| p.fd(fd).unwrap_or_else(|_| self.desc(File::Null, FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0))); [get(0), get(1), get(2)] } };
                self.spawn(p, args, (0..).zip(stdio).collect()).await.map(|pid| Val::Num(pid as u64))
            }
            Req::SpawnWith { args, closed_from, fds } => {
                let mut child: BTreeMap<Fd, Rc<Desc>> = {
                    let closed = p.close_on_exec.borrow();
                    // Directories that a program gets at its start are its own.
                    p.fds.borrow().iter().filter(|(fd, d)| closed_from.is_none_or(|n| **fd < n) && !closed.contains(fd) && !matches!(d.file, File::Dir { preopen: Some(_), .. })).map(|(fd, d)| (*fd, d.clone())).collect()
                };
                for (fd, from) in fds { match from { Some(from) => { child.insert(fd, p.fd(from)?); } None => { child.remove(&fd); } } }
                self.spawn(p, args, child).await.map(|pid| Val::Num(pid as u64))
            }
            Req::Wait { pid } => {
                let child = self.proc(pid).filter(|c| c.ppid == p.pid).ok_or(Code::ECHILD)?;
                let s = self.interruptible(p, child.changed.until(|| child.status.borrow().clone())).await?;
                self.reap(&child);
                Ok(Val::Status(s))
            }
            Req::Kill { pid, signal } => {
                // An ended child stays until its parent has asked about it.
                let target = self.proc(pid).filter(|t| t.alive() || (t.ppid == p.pid && !t.reaped.get() && p.ppid != 0)).ok_or_else(|| Error::new(Code::ESRCH, pid.to_string()))?;
                if p.ppid != 0 && target.session != p.session { return Err(Error::new(Code::EPERM, "the process belongs to another terminal")); }
                if target.ppid == 0 { return Err(Error::new(Code::EPERM, "this is the desktop")); }
                self.signal_from(&target, signal, p.pid);
                Ok(Val::Unit)
            }
            Req::Ps => Ok(Val::Procs(self.processes())),
            Req::System => Ok(Val::System(Box::new(self.system()))),
            Req::Space => { let (all, free) = self.host.space().await.ok_or(Code::ENOSYS)?; Ok(Val::Span(all as f64, free as f64)) }
            Req::Times => Ok(Val::Span(p.work.ms(self.clock.steady_ms()), p.work.children.get())),
            Req::ProcLink { pid, name } => {
                let q = self.proc(pid).filter(|q| self.listed(q)).ok_or(Code::ENOENT)?;
                let to = match &*name { "exe" => q.exe.borrow().clone(), "cwd" => q.cwd.borrow().clone(), "root" => "/".into(), _ => return Err(Code::EINVAL.into()) };
                if to.is_empty() { return Err(Code::ENOENT.into()); }
                Ok(Val::Text(to))
            }
            Req::Exit { code, error } => { self.finish(p, ExitStatus { code, signal: None, error }); Ok(Val::Unit) }
            Req::TtySize { fd } => { let (cols, rows) = self.tty(p, fd)?.size(); Ok(Val::Size { cols, rows }) }
            Req::TtyRaw { fd, raw } => { self.tty(p, fd)?.set_raw(raw); Ok(Val::Unit) }
            Req::TtyForeground { fd, pids } => {
                let t = self.tty(p, fd)?;
                if pids.iter().any(|q| self.proc(*q).is_some_and(|q| q.session != p.session)) { return Err(Code::EPERM.into()); }
                t.set_foreground(pids);
                Ok(Val::Num(t.interrupts()))
            }
            Req::ThreadSpawn { arg } => {
                self.room_for_worker()?;
                let tid = p.next_thread.replace(p.next_thread.get() + 1);
                let w = p.worker.borrow();
                w.as_ref().ok_or(Code::ENOTSUP)?.start_thread(ProcessInit { booted_ms: self.booted_ms, pid: p.pid, argv: p.argv.borrow().clone(), env: p.env.borrow().clone(), thread: Some((tid, arg)), shared_memory: None, fork: None, begin: p.begin(None) })?;
                p.threads.set(p.threads.get() + 1);
                Ok(Val::Num(tid as u64))
            }
            Req::WindowOpen { title, width, height, options } => {
                if options.popup && options.owner.is_none() { return Err(Error::new(Code::EINVAL, "a popup belongs to a window")); }
                let owner = options.owner.map(|fd| window(p, fd).map(|w| w.id)).transpose()?;
                let w = {
                    let mut all = self.windows.borrow_mut();
                    all.retain(|_, w| w.strong_count() > 0);
                    if all.values().filter_map(Weak::upgrade).filter(|w| w.pid == p.pid).count() >= MAX_WINDOWS { return Err(Error::new(Code::EMFILE, "too many windows")); }
                    let id = self.next_window.replace(self.next_window.get() + 1);
                    let w = Window::open(id, p.pid, title, (width, height), owner, &options, self.host.clone())?;
                    all.insert(id, Rc::downgrade(&w));
                    w
                };
                Ok(Val::Num(p.add_fd(self.desc(File::Window(w), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0)))? as u64))
            }
            Req::WindowTitle { fd, title } => { window(p, fd)?.set_title(title); Ok(Val::Unit) }
            Req::WindowSet { fd, change } => window(p, fd)?.set(change).map(|_| Val::Unit),
            Req::Choose(ask) => {
                let owner = ask.owner.map(|fd| window(p, fd).map(|w| w.id)).transpose()?;
                let paths = self.interruptible(p, self.host.choose(p.pid, ask, owner)).await?;
                Ok(Val::Text(paths.unwrap_or_default().iter().map(|p| format!("{p}\0")).collect()))
            }
            Req::Terminal(mut ask) => {
                if ask.args.argv.is_empty() { return Err(Code::EINVAL.into()); }
                let a = &mut ask.args;
                (a.stdio, a.preopens, a.grants) = (None, None, Some(p.grants.borrow().clone()));
                a.cwd.get_or_insert_with(|| p.cwd.borrow().clone()); a.env.get_or_insert_with(|| p.env.borrow().clone());
                self.interruptible(p, self.host.terminal(p.pid, ask)).await?;
                Ok(Val::Unit)
            }
            Req::WindowPresent { fd, width, height } => { let w = window(p, fd)?; let pixels = attached.ok_or(Code::EINVAL)?; self.interruptible(p, w.present((width, height), pixels)).await?.map(|_| Val::Unit) }
            Req::WindowEvent { fd } => Ok(Val::WindowEvent(window(p, fd)?.next())),
            Req::SoundOpen { rate, channels, format } => {
                let s = self.new_sound(p.pid, rate, channels, format, None)?;
                Ok(Val::Num(p.add_fd(self.desc(File::Sound(s), FdFlags { write: true, ..FdFlags::default() }, (0, 0)))? as u64))
            }
            Req::Dsp { fd, ask } => { let d = p.fd(fd)?; let File::Dsp(s) = &d.file else { return Err(Code::ENOTTY.into()) }; self.interruptible(p, s.ask(ask)).await?.map(Val::Dsp) }
            Req::SoundControl { fd, what } => { let s = sound(p, fd)?; self.interruptible(p, s.control(what)).await?.map(|n| if what == usi::SoundControl::Queued { Val::Num(n) } else { Val::Unit }) }
            Req::Dup { fd, to } => {
                let d = p.fd(fd)?;
                let Some(to) = to else { return Ok(Val::Num(p.add_fd(d)? as u64)) };
                if to >= p.max_fds.get() { return Err(Code::EBADF.into()); }
                if fd != to { p.close_on_exec.borrow_mut().remove(&to); }
                let old = p.fds.borrow_mut().insert(to, d);
                if let Some(o) = old { self.closed(p, &o); }
                Ok(Val::Num(to as u64))
            }
            Req::WaitAny { pids, block } => {
                if pids.is_empty() { return Err(Code::ECHILD.into()); }
                let children = pids.iter().map(|q| self.proc(*q).filter(|c| c.ppid == p.pid).ok_or(Code::ECHILD)).collect::<Result<Vec<_>, _>>()?;
                let ended = || children.iter().find_map(|c| c.status.borrow().clone().map(|s| { self.reap(c); (c.pid, s) }));
                if !block { return Ok(Val::Child(ended())); }
                let wait = poll_fn(|cx| match ended() { Some(e) => Poll::Ready(e), None => { for c in &children { c.changed.add(cx.waker()); } Poll::Pending } });
                self.interruptible(p, wait).await.map(|e| Val::Child(Some(e)))
            }
            Req::Getpid => Ok(Val::Num(p.pid as u64)),
            Req::ReadLine { fd, len } => {
                let (d, len) = (p.fd(fd)?, (len as usize).min(usi::MAX_IO));
                match &d.file {
                    File::PipeRead(pipe) | File::PipeBoth(pipe) => self.interruptible(p, pipe.read_line(len)).await.map(Val::Data),
                    File::Node(_) => {
                        // Reads ahead, and then puts the position back behind the line.
                        let (start, mut out) = (d.pos.get(), vec![]);
                        while out.len() < len {
                            let b = self.read(p, fd, (len - out.len()).min(4096), None).await?;
                            if b.is_empty() { break; }
                            match b.iter().position(|c| *c == b'\n') { Some(i) => { out.extend(&b[..=i]); break; } None => out.extend(b) }
                        }
                        d.pos.set(start + out.len() as u64);
                        Ok(Val::Data(out))
                    }
                    _ => self.read(p, fd, len, None).await.map(Val::Data),
                }
            }
            Req::Keyed { .. } | Req::CpuAlarm { .. } | Req::Tty { .. } | Req::Processors { .. } | Req::Policy { .. } | Req::WhenParentEnds { .. } | Req::Interrupt { .. } | Req::SignalsPending | Req::SignalSender { .. } | Req::Priority { .. } | Req::WaitSignal { .. } | Req::Borrow | Req::As { .. } | Req::Fork { .. } | Req::Exec { .. } | Req::CloseOnExec { .. } | Req::DupAbove { .. } | Req::Group { .. } | Req::Session { .. } | Req::KillGroup { .. } | Req::Signals { .. } | Req::TakeSignals | Req::Alarm { .. } | Req::WaitFor { .. } | Req::TtyGroup { .. } | Req::TtyMode { .. } | Req::PathOf { .. } | Req::Limit { .. } | Req::MaxFds { .. } => self.process_call(p, req, attached).await,
            Req::Lock { fd, kind, start, len, to, block } => self.lock(p, fd, kind, (start, len), to, block).await,
            Req::LockedBy { fd, kind, start, len, exclusive } => self.locked_by(p, fd, kind, (start, len), exclusive),
            Req::ThreadDone => { p.threads.set(p.threads.get().saturating_sub(1)); Ok(Val::Unit) }
        }
    }
    fn closed(&self, p: &Proc, d: &Desc) { if let File::Node(n) = &d.file { self.locks.closed(p.pid, n); } }
    pub(super) fn tty(&self, p: &Proc, fd: Fd) -> Result<Rc<Tty>> { match &p.fd(fd)?.file { File::Tty(t) | File::Screen(t) => Ok(t.clone()), _ => Err(Code::ENOTTY.into()) } }
    /// A terminal by its number, if this process may open it: its own, or one of the same launch.
    pub(super) fn numbered(&self, p: &Proc, path: &str) -> Option<Rc<Tty>> {
        let n = path.strip_prefix("/dev/pts/")?;
        let t = self.ttys.borrow().get(&n.parse().ok().filter(|i: &u32| i.to_string() == n)?)?.upgrade()?;
        (!t.is_hung_up() && (p.ppid == 0 || t.owner.get() == p.session || p.terminal.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, &t)))).then_some(t)
    }
    /// Gives a terminal the lowest number that is free, and a way to reach its programs.
    pub(super) fn number(&self, t: &Rc<Tty>) {
        let k = self.me.clone();
        t.on_signal(Box::new(move |_, group, s| k.upgrade().is_some_and(|k| k.signal_group(group, s))));
        let mut all = self.ttys.borrow_mut();
        all.retain(|_, t| t.upgrade().is_some_and(|t| !t.is_hung_up()));
        let n = (0..).find(|n| !all.contains_key(n)).expect("a free number");
        t.number.set(n); all.insert(n, Rc::downgrade(t));
    }

    async fn open(&self, p: &Proc, at: At, f: OpenFlags, last: Last) -> Reply {
        let last = if f.create && f.exclusive { Last::Itself } else { last };
        let w = if f.write || f.create || f.truncate { p.resolve(&self.vfs, &at, last)? } else { self.existing(p, &at, last).await? };
        let flags = FdFlags { read: f.read, write: f.write, append: f.append, nonblock: f.nonblock };
        if w.path == clipboard::PATH { return Ok(Val::Num(p.add_fd(self.desc(File::Clipboard(self.clipboard.open(p.ppid == 0, &f)), flags, f.rights))? as u64)); }
        if w.path == dsp::PATH {
            // There is no microphone. Who asks for both only gets the one, as from a card that has no other.
            if !f.write { return Err(Error::new(Code::ENXIO, "no microphone")); }
            return Ok(Val::Num(p.add_fd(self.desc(File::Dsp(dsp::Dsp::new(p.pid)), flags, f.rights))? as u64));
        }
        if let Some(file) = device(&w.path) { return Ok(Val::Num(p.add_fd(self.desc(file, flags, f.rights))? as u64)); }
        if w.path == "/dev/ptmx" {
            let t = Rc::new(Tty::pseudo());
            self.number(&t); t.owner.set(p.session);
            return Ok(Val::Num(p.add_fd(self.desc(File::Screen(t), flags, f.rights))? as u64));
        }
        if let Some(t) = self.numbered(p, &w.path) {
            if t.locked.get() { return Err(Code::EIO.into()); }
            return Ok(Val::Num(p.add_fd(self.desc(File::Tty(t), flags, f.rights))? as u64));
        }
        if w.path == "/dev/tty" { let t = p.terminal.borrow().clone().ok_or(Code::ENXIO)?; return Ok(Val::Num(p.add_fd(self.desc(File::Tty(t), flags, f.rights))? as u64)); }
        if let Some(fd) = p.descriptor(&w.path) {
            let d = p.fd(fd?)?;
            // As on Linux, a file is opened again and has its own position.
            let path = match &d.file { File::Node(n) => n.path(), _ => None };
            let Some(path) = path else { return Ok(Val::Num(p.add_fd(d)? as u64)) };
            let n = self.vfs.open(&path, f).await?;
            return Ok(Val::Num(p.add_fd(self.desc(File::Node(n), flags, f.rights))? as u64));
        }
        if let Some(n) = self.proc_node(p, &w.path) {
            // As on Linux, what is there is not written, and nothing is made.
            let n = match n { Err(e) if f.create && e.code == Code::ENOENT && vfs::path::within(&w.path, "/dev") => return Err(Error::new(Code::EACCES, w.path)), Err(e) => return Err(e), Ok(_) if f.write || f.create || f.truncate => return Err(Error::new(Code::EACCES, w.path)), Ok(n) => n };
            let file = if n.is_dir() { File::Dir { path: RefCell::new(n.path()), preopen: None } } else if f.directory || w.must_be_dir { return Err(Error::new(Code::ENOTDIR, w.path)) } else { File::Made(Rc::new(self.proc_text(p, &n)?)) };
            return Ok(Val::Num(p.add_fd(self.desc(file, flags, f.rights))? as u64));
        }
        self.check(p, &w.path, f.write || f.create || f.truncate).await?;
        if let Err(e) = self.may(p, &w.path, (f.read as u16) << 2 | ((f.write || f.truncate) as u16) << 1).await {
            // As on Linux, what the thing is comes before who may have it.
            let dir = self.vfs.look(&w.path).await.is_ok_and(|s| s.kind == NodeKind::Dir);
            return Err(if f.create && f.exclusive { Error::new(Code::EEXIST, w.path) } else if !dir && (f.directory || w.must_be_dir) { Error::new(Code::ENOTDIR, w.path) } else if dir && (f.write || f.create || f.truncate) { Error::new(Code::EISDIR, w.path) } else { e });
        }
        if f.create && self.fixed(p, &w.path) && self.vfs.look(&w.path).await.is_err() { return Err(Error::new(Code::EACCES, w.path)); }
        let f = OpenFlags { mode: (p.ppid != 0).then(|| f.mode.unwrap_or(0o666) & !p.umask.get()), ..f };
        if !(f.read || f.write || f.create || f.truncate) && let Ok(s) = self.vfs.look(&w.path).await && matches!(s.kind, NodeKind::Link | NodeKind::Pipe | NodeKind::Socket) {
            if f.directory || w.must_be_dir { return Err(Error::new(Code::ENOTDIR, w.path)); }
            return Ok(Val::Num(p.add_fd(self.desc(File::Spot(w.path), flags, f.rights))? as u64));
        }
        if let Some((ino, mode)) = self.vfs.pipe(&w.path) {
            if f.create && f.exclusive { return Err(Error::new(Code::EEXIST, w.path)); }
            if f.directory || w.must_be_dir { return Err(Error::new(Code::ENOTDIR, w.path)); }
            return Ok(Val::Num(p.add_fd(self.open_pipe(p, ino, mode, flags, f.rights, f.asks && !f.nonblock).await?)? as u64));
        }
        if self.vfs.is_socket(&w.path) { return Err(Error::new(if f.create && f.exclusive { Code::EEXIST } else if f.directory || w.must_be_dir { Code::ENOTDIR } else { Code::ENXIO }, w.path)); }
        let heard = self.watchers.wanted(&w.path, inotify::CREATE | inotify::MODIFY | inotify::OPEN);
        let (path, new) = (if heard { w.path.clone() } else { String::new() }, heard && f.create && self.vfs.look(&w.path).await.is_err());
        let dir = |path| File::Dir { path: RefCell::new(path), preopen: None };
        let file = if f.directory || w.must_be_dir {
            let writes = f.write || f.create || f.truncate;
            match self.vfs.stat(&w.path).await {
                Ok(_) if f.create && f.exclusive => return Err(Error::new(Code::EEXIST, w.path)),
                Ok(s) if s.kind != NodeKind::Dir => return Err(Error::new(Code::ENOTDIR, w.path)),
                Ok(_) if writes => return Err(Error::new(Code::EISDIR, w.path)),
                Ok(_) => dir(w.path),
                Err(e) if e.code == Code::ENOENT && f.create => return Err(Error::new(Code::EISDIR, w.path)),
                Err(e) => return Err(e),
            }
        } else {
            // Most opens are of files, so this asks storage only once for those.
            match self.vfs.open(&w.path, f).await {
                Ok(n) => File::Node(n),
                Err(e) if e.code == Code::EISDIR && !(f.write || f.create || f.truncate) => dir(w.path),
                Err(e) => return Err(e),
            }
        };
        if heard {
            if new { self.watchers.tell(&path, inotify::CREATE); }
            self.watchers.tell(&path, inotify::OPEN | if matches!(file, File::Dir { .. }) { inotify::ISDIR } else { 0 });
            if f.truncate && !new { self.watchers.tell(&path, inotify::MODIFY); }
        }
        // From here the descriptor owns the node, so an error closes it again.
        let d = self.desc(file, flags, f.rights);
        if f.create { self.vfs.save_links().await?; }
        Ok(Val::Num(p.add_fd(d)? as u64))
    }
    /// Whether the owner's bits of a mode allow this: 4 to read, 2 to write, 1 to start or enter. The desktop may do everything.
    pub(super) async fn may(&self, p: &Proc, path: &str, want: u16) -> Result<()> {
        if p.ppid == 0 || self.vfs.mode(path).is_none_or(|m| m >> 6 & want == want) { return Ok(()); }
        // Others may have removed it meanwhile.
        if self.vfs.look(path).await.is_err() { return Ok(()); }
        Err(Error::new(Code::EACCES, path))
    }
    /// The name of a socket, in which a path is as short as it can be.
    async fn socket_name(&self, p: &Proc, name: String, last: Last) -> Result<String> {
        if !name.starts_with('/') { return Ok(name); }
        Ok(self.existing(p, &At { dir: None, path: name }, last).await?.path)
    }
    /// The same of one that a process wants to speak to, if it may. Only those with a path have a mode.
    async fn may_send(&self, p: &Proc, name: String) -> Result<String> {
        let name = self.socket_name(p, name, Last::Follow).await?;
        if !name.starts_with('/') { return Ok(name); }
        self.may(p, &name, 2).await?;
        if !self.vfs.is_socket(&name) && self.vfs.look(&name).await.is_ok() { return Err(Error::new(Code::ECONNREFUSED, name)); }
        Ok(name)
    }
    /// A slash behind the name says that a folder is there.
    async fn folder_if_said(&self, w: &Place) -> Result<()> { if w.must_be_dir && self.vfs.look(&w.path).await?.kind != NodeKind::Dir { Err(Error::new(Code::ENOTDIR, &*w.path)) } else { Ok(()) } }
    /// A folder has another path now: so it has for those who have it open, or work in it.
    fn moved(&self, from: &str, to: &str) {
        let new = |path: &RefCell<String>| { let mut p = path.borrow_mut(); if path::within(&p, from) { *p = format!("{to}{}", &p[from.len()..]); } };
        for q in self.procs.borrow().values() { new(&q.cwd); for d in q.fds.borrow().values() { if let File::Dir { path, .. } = &d.file { new(path); } } }
    }
    /// Where something new may be made.
    async fn new_place(&self, p: &Proc, at: &At) -> Result<Place> {
        let w = p.resolve(&self.vfs, at, Last::Itself)?;
        // As on Linux, nothing is made there.
        if path::within(&w.path, "/proc") { return Err(Error::new(if self.proc_node(p, &w.path).is_some_and(|n| n.is_ok()) { Code::EEXIST } else { Code::ENOENT }, w.path)); }
        self.check(p, &w.path, true).await?; self.may_make(p, &w.path).await?;
        Ok(w)
    }
    async fn new_file(&self, p: &Proc, at: &At) -> Result<String> { let w = self.new_place(p, at).await?; if w.must_be_dir { return Err(Error::new(if self.vfs.look(&w.path).await.is_ok() { Code::EEXIST } else { Code::ENOENT }, w.path)); } Ok(w.path) }
    /// How much may still be written at `from`, by the limit for the size of files. Without room that is a signal too.
    fn room_in_file(&self, p: &Proc, from: u64) -> Result<u64> {
        let (most, _) = p.limit(FSIZE)?;
        if from < most { return Ok(most - from); }
        self.signal(p, Signal::Xfsz);
        Err(Code::EFBIG.into())
    }
    /// Whether nothing may be made or removed in the folder of `path`.
    fn fixed(&self, p: &Proc, path: &str) -> bool { p.ppid != 0 && self.vfs.mode(path::dirname(path)).is_some_and(|m| m & 0o300 != 0o300) }
    async fn may_make(&self, p: &Proc, path: &str) -> Result<()> {
        if !self.fixed(p, path) { return Ok(()); }
        if self.vfs.look(path::dirname(path)).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, path)); }
        Err(Error::new(if self.vfs.look(path).await.is_ok() { Code::EEXIST } else { Code::EACCES }, path))
    }
    async fn may_remove(&self, p: &Proc, path: &str) -> Result<()> {
        if !self.fixed(p, path) { return Ok(()); }
        Err(Error::new(if self.vfs.look(path).await.is_ok() { Code::EACCES } else { Code::ENOENT }, path))
    }
    /// Opens a pipe with a name. That waits for somebody who opens the other end.
    async fn open_pipe(&self, p: &Proc, ino: u64, mode: u16, flags: FdFlags, rights: (u64, u64), asks: bool) -> Result<Rc<Desc>> {
        // The desktop would wait for ever.
        if p.ppid == 0 { return Err(Error::new(Code::ENOTSUP, "this is a pipe between programs")); }
        let pipe = {
            let mut all = self.pipes.borrow_mut();
            all.retain(|_, p| p.strong_count() > 0);
            all.get(&ino).and_then(Weak::upgrade).unwrap_or_else(|| { let new = Pipe::with_name(PIPE_SIZE, ino, mode); all.insert(ino, Rc::downgrade(&new)); new })
        };
        let file = match (flags.read, flags.write) {
            (true, true) => { pipe.open_reader(); pipe.open_writer(); File::PipeBoth(pipe.clone()) }
            (true, false) => { pipe.open_reader(); File::PipeRead(pipe.clone()) }
            (false, true) if asks && pipe.reader_gone() => return Err(Code::EAGAIN.into()),
            (false, true) if flags.nonblock && pipe.reader_gone() => return Err(Code::ENXIO.into()),
            (false, true) => { pipe.open_writer(); File::PipeWrite(pipe.clone()) }
            (false, false) => return Err(Code::EINVAL.into()),
        };
        // It closes the pipe again when the wait is given up.
        let d = self.desc(file, flags, rights);
        if !asks && !flags.nonblock && !(flags.read && flags.write) { self.interruptible(p, pipe.meet(flags.write)).await?; }
        Ok(d)
    }
    async fn read(&self, p: &Proc, fd: Fd, len: usize, at: Option<u64>) -> Result<Vec<u8>> {
        let d = p.fd(fd)?;
        if !matches!(d.file, File::Dir { .. }) && !d.flags.get().read { return Err(Code::EBADF.into()); }
        if at.is_some() && matches!(d.file, File::PipeRead(_) | File::PipeBoth(_) | File::Tty(_) | File::Screen(_) | File::Socket(_) | File::Datagram(_) | File::Event(_) | File::Timer { .. } | File::Signals(_) | File::Epoll(_) | File::Watcher(_)) { return Err(Code::ESPIPE.into()); }
        if matches!(d.file, File::Event(_) | File::Timer { .. }) && len < 8 || matches!(d.file, File::Signals(_)) && len < 128 { return Err(Code::EINVAL.into()); }
        // Of a pipe with a name that nobody has opened for writing yet, reading finds the end.
        let idle = d.flags.get().nonblock && !match &d.file { File::PipeRead(p) => p.readable(), _ => self.ready(&d, Want::Read) };
        match &d.file {
            File::Spot(_) => Err(Code::EBADF.into()),
            File::Node(n) => { let b = self.vfs.read(n, at.unwrap_or(d.pos.get()), len).await?; if at.is_none() { d.pos.set(d.pos.get() + b.len() as u64); }
                if !b.is_empty() && self.watchers.any() && let Some(p) = n.path() { self.watchers.tell(&p, inotify::ACCESS); } Ok(b) }
            File::Dir { .. } => Err(Code::EISDIR.into()),
            File::Made(b) => { let from = (at.unwrap_or(d.pos.get()) as usize).min(b.len()); let part = b[from..(from + len).min(b.len())].to_vec(); if at.is_none() { d.pos.set((from + part.len()) as u64); } Ok(part) }
            File::Socket(s) if idle => { s.stream(false).await?; Err(Code::EAGAIN.into()) }
            _ if idle => Err(Code::EAGAIN.into()),
            File::PipeRead(pipe) | File::PipeBoth(pipe) => self.interruptible(p, pipe.read(len)).await,
            File::Socket(s) => { let (from, _) = self.interruptible(p, s.stream(!d.flags.get().nonblock)).await??; let b = self.interruptible(p, from.read(len)).await?; match s.failed.get() { Some(why) if b.is_empty() && len > 0 => { s.failed.set(None); Err(why.into()) } _ => Ok(b) } }
            File::Datagram(s) => self.interruptible(p, s.receive(len, false, true)).await?.map(|(data, _)| data),
            File::Tty(t) => self.read_tty(p, t, len).await,
            File::Screen(t) => self.interruptible(p, t.changed.until(|| t.take_printed(len))).await?,
            File::Null => Ok(vec![]),
            File::Zero | File::Full => Ok(vec![0; len]),
            File::Clipboard(c) => { let part = c.read(at.unwrap_or(d.pos.get()), len); if at.is_none() { d.pos.set(d.pos.get() + part.len() as u64); } Ok(part) }
            File::Random(_) => { let mut b = vec![0; len]; self.host.random(&mut b); Ok(b) }
            File::Window(_) => Err(Code::EINVAL.into()),
            File::PipeWrite(_) | File::Sound(_) | File::Dsp(_) => Err(Code::EBADF.into()),
            File::Event(e) => self.interruptible(p, e.take()).await.map(|v| v.to_le_bytes().to_vec()),
            File::Timer { timer, .. } => self.interruptible(p, timer.changed.until(|| Some(timer.take(&self.clock)).filter(|n| *n > 0))).await.map(|n| n.to_le_bytes().to_vec()),
            File::Signals(s) => {
                let mut out = vec![];
                self.interruptible(p, p.changed.until(|| self.ready(&d, Want::Read).then_some(()))).await?;
                while out.len() + 128 <= len && let Some(b) = self.take_signal_info(p, s.set.get()) { out.extend(b); }
                Ok(out)
            }
            File::Watcher(w) => self.interruptible(p, w.changed.until(|| w.readable().then(|| w.take(len)))).await?,
            File::Epoll(_) => Err(Code::EINVAL.into()),
        }
    }
    async fn splice(&self, p: &Proc, (from, from_at): (Fd, Option<u64>), (to, to_at): (Fd, Option<u64>), len: usize, now: bool) -> Result<usize> {
        let (a, b) = (p.fd(from)?, p.fd(to)?);
        let (fa, fb) = (a.flags.get(), b.flags.get());
        if !fa.read || !fb.write { return Err(Code::EBADF.into()); }
        let pipe = |d: &Desc| match &d.file { File::PipeRead(q) | File::PipeWrite(q) | File::PipeBoth(q) => Some(q.clone()), _ => None };
        let (source, target) = (pipe(&a), pipe(&b));
        if source.is_none() && target.is_none() || source.as_ref().zip(target.as_ref()).is_some_and(|(a, b)| Rc::ptr_eq(a, b)) { return Err(Code::EINVAL.into()); }
        if source.is_some() && from_at.is_some() || target.is_some() && to_at.is_some() { return Err(Code::ESPIPE.into()); }
        if len == 0 { return Ok(0); }
        let now = now || fa.nonblock || fb.nonblock;
        // A socket goes by its own flag alone.
        let (source, wait_source) = match &a.file { File::Socket(s) => (Some(self.interruptible(p, s.stream(!fa.nonblock)).await??.0), !fa.nonblock), _ => (source, !now) };
        let (target, wait_target) = match &b.file { File::Socket(s) => (Some(self.interruptible(p, s.stream(!fb.nonblock)).await??.1), !fb.nonblock), _ => (target, !now) };
        loop {
            if let Some(s) = &source {
                if !s.readable() { if !wait_source { return Err(Code::EAGAIN.into()); } self.interruptible(p, s.changed.until(|| s.readable().then_some(()))).await?; }
                // The end, or why there is one.
                if s.is_empty() { return self.read(p, from, len, None).await.map(|b| b.len()); }
            }
            let Some(t) = &target else { break };
            if t.reader_gone() || t.writable() { break; }
            if !wait_target { return Err(Code::EAGAIN.into()); }
            self.interruptible(p, t.changed.until(|| t.writable().then_some(()))).await?;
        }
        // From here nothing waits between looking at the data and taking it, unless it goes to a file.
        let room = target.as_ref().filter(|t| !t.reader_gone()).map_or(len, |t| len.min(t.space()));
        let data = match &source { Some(s) => s.peek(room).await, None => self.read(p, from, room, from_at).await? };
        if data.is_empty() { return Ok(0); }
        let went = match &target { Some(t) if !t.reader_gone() => t.write_now(&data, p.pid).map(|n| n as u64), _ => self.write(p, to, &data, to_at).await.and_then(|v| v.num()) };
        let n = *went.as_ref().unwrap_or(&0) as usize;
        match &source { Some(s) => { if n > 0 { s.read(n).await; } } None if from_at.is_none() && matches!(a.file, File::Node(_)) => a.pos.set(a.pos.get() - (data.len() - n) as u64), None => {} }
        went.map(|_| n)
    }
    async fn write(&self, p: &Proc, fd: Fd, data: &[u8], at: Option<u64>) -> Reply { self.write_to(p, fd, data, at, false).await }
    async fn write_to(&self, p: &Proc, fd: Fd, data: &[u8], at: Option<u64>, quiet: bool) -> Reply {
        let d = p.fd(fd)?;
        if !d.flags.get().write { return Err(Code::EBADF.into()); }
        match &d.file {
            File::Spot(_) => return Err(Code::EBADF.into()),
            File::Node(n) => {
                let pos = if at.is_none() && d.flags.get().append { None } else { Some(at.unwrap_or(d.pos.get())) };
                let data = if data.is_empty() || p.limits.borrow().is_empty() { data } else { let room = self.room_in_file(p, pos.unwrap_or_else(|| n.size()))?; &data[..data.len().min(room.min(1 << 31) as usize)] };
                let end = self.vfs.write(n, pos, data).await?;
                if at.is_none() { d.pos.set(end); }
                if !data.is_empty() && self.watchers.any() && let Some(p) = n.path() { self.watchers.tell(&p, inotify::MODIFY); }
                return Ok(Val::Num(data.len() as u64));
            }
            File::PipeWrite(_) | File::PipeBoth(_) | File::Socket(_) => {
                let pipe = match &d.file { File::PipeWrite(pipe) | File::PipeBoth(pipe) => pipe.clone(), File::Socket(s) => self.interruptible(p, s.stream(!d.flags.get().nonblock)).await??.1, _ => unreachable!() };
                // Why a connection was cut off is told once, in place of a signal.
                if let File::Socket(s) = &d.file && pipe.reader_gone() && let Some(why) = s.failed.take() { return Err(why.into()); }
                let done = Cell::new(0);
                let written = if d.flags.get().nonblock { Ok(pipe.write_now(data, p.pid).map(|n| done.set(n))) } else { self.interruptible(p, pipe.write_counting(data, &done, p.pid)).await };
                match written {
                    Ok(Ok(())) if done.get() < data.len() => return Ok(Val::Num(done.get() as u64)),
                    Ok(Err(e)) if e.code == Code::EAGAIN => return Err(e),
                    Ok(Ok(())) => {}
                    // As on Unix, writing to a pipe nobody reads ends the program quietly (`yes | head`), unless it asked otherwise.
                    Ok(Err(e)) => { if e.code == Code::EPIPE && p.ppid != 0 && !quiet { self.signal(p, Signal::Pipe); } return Err(e); }
                    Err(_) if done.get() > 0 => return Ok(Val::Num(done.get() as u64)),
                    Err(e) => return Err(e),
                }
            }
            File::Tty(t) => self.interruptible(p, t.write(data)).await??,
            File::Screen(t) => { if !t.takes_keys() { if d.flags.get().nonblock { return Err(Code::EAGAIN.into()); } self.interruptible(p, t.changed.until(|| t.takes_keys().then_some(()))).await?; } t.input(data); }
            File::Datagram(s) => return self.interruptible(p, self.send_datagram(p, s, None, data, !d.flags.get().nonblock)).await?.map(|n| Val::Num(n as u64)),
            File::Dsp(s) => return Ok(Val::Num((if d.flags.get().nonblock { s.write(self, data, true).await } else { self.interruptible(p, s.write(self, data, false)).await? })? as u64)),
            File::Sound(s) => return Ok(Val::Num((if d.flags.get().nonblock { s.write(data, true).await } else { self.interruptible(p, s.write(data, false)).await? })? as u64)),
            File::Null | File::Zero | File::Random(_) => {}
            File::Full => return Err(Code::ENOSPC.into()),
            File::Clipboard(c) => c.write(data)?,
            File::Event(e) => {
                let v = u64::from_le_bytes(data.get(..8).ok_or(Code::EINVAL)?.try_into().expect("8 bytes"));
                if d.flags.get().nonblock { e.add_now(v)?; } else { self.interruptible(p, e.add(v)).await??; }
                return Ok(Val::Num(8));
            }
            File::Dir { .. } | File::PipeRead(_) | File::Window(_) | File::Made(_) | File::Watcher(_) => return Err(Code::EBADF.into()),
            File::Timer { .. } | File::Signals(_) | File::Epoll(_) => return Err(Code::EINVAL.into()),
        }
        Ok(Val::Num(data.len() as u64))
    }
    fn socket(&self, s: Rc<Socket>) -> Rc<Desc> { self.desc(File::Socket(s), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0)) }
    pub(super) fn new_sound(&self, pid: Pid, rate: u32, channels: u32, format: usi::SoundFormat, ahead: Option<u32>) -> Result<Rc<Sound>> {
        let mut all = self.sounds.borrow_mut();
        all.retain(|_, s| s.strong_count() > 0);
        if all.values().filter_map(Weak::upgrade).filter(|s| s.pid == pid).count() >= MAX_WINDOWS { return Err(Error::new(Code::EMFILE, "too many sounds")); }
        let id = self.next_sound.replace(self.next_sound.get() + 1);
        let s = Sound::open(id, pid, rate, channels, format, ahead, self.host.clone())?;
        all.insert(id, Rc::downgrade(&s));
        Ok(s)
    }
    async fn look(&self, p: &Proc, w: Place, follow: bool) -> Result<usi::Stat> {
        if !follow && !w.must_be_dir && (device_link(&w.path).is_some() || self.proc_link(p, &w.path).is_some()) { return Ok(usi::Stat { kind: NodeKind::Link, size: 0, mtime_ms: self.booted_ms, atime_ms: self.booted_ms, ino: u64::MAX, mode: None, links: 1 }); }
        if let Some(t) = self.numbered(p, &w.path) { let now = self.clock.now_ms(); return Ok(usi::Stat { kind: NodeKind::Device, size: 0, mtime_ms: now, atime_ms: now, ino: t.number.get() as u64 + 3, mode: Some(t.rights.get()), links: 1 }); }
        if w.path == "/dev/tty" || is_device(&w.path) { return Ok(usi::Stat { kind: NodeKind::Device, size: 0, mtime_ms: 0.0, atime_ms: 0.0, ino: u64::MAX, mode: None, links: 1 }); }
        if let Some(d) = p.descriptor(&w.path) { let i = self.fd_info(p, d?).await?.fd_info()?; return Ok(usi::Stat { kind: match i.kind { FdKind::Dir => NodeKind::Dir, FdKind::File => NodeKind::File, _ => NodeKind::Device }, size: i.size, mtime_ms: i.mtime_ms, atime_ms: i.atime_ms, ino: i.ino, mode: None, links: 1 }); }
        if let Some(n) = self.proc_node(p, &w.path) {
            let n = n?;
            if w.must_be_dir && !n.is_dir() { return Err(Error::new(Code::ENOTDIR, w.path)); }
            return Ok(usi::Stat { kind: if n.is_dir() { NodeKind::Dir } else { NodeKind::File }, size: 0, mtime_ms: self.clock.now_ms(), atime_ms: self.clock.now_ms(), ino: n.ino(), mode: None, links: 1 });
        }
        self.check(p, &w.path, false).await?;
        // The desktop decides by this what to ask the user.
        let s = if p.ppid == 0 { self.vfs.stat(&w.path).await? } else { self.vfs.look(&w.path).await? };
        if w.must_be_dir && s.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); }
        Ok(s)
    }
    async fn fd_info(&self, p: &Proc, fd: Fd) -> Reply {
        let d = p.fd(fd)?;
        let mut i = FdInfo { kind: FdKind::Null, size: 0, mtime_ms: 0.0, atime_ms: 0.0, ino: 0, flags: d.flags.get(), rights: d.rights.get(), preopen: None, mode: None, links: 1 };
        match &d.file {
            File::Node(n) => { let s = self.vfs.stat_open(n); i.kind = FdKind::File; i.size = s.size; i.mtime_ms = s.mtime_ms; i.atime_ms = s.atime_ms; i.ino = s.ino; i.mode = s.mode; i.links = s.links; }
            File::Dir { path, preopen } => { i.kind = FdKind::Dir; i.preopen = preopen.clone(); let path = &path.borrow().clone(); if self.proc_node(p, path).is_some() { i.ino = procfs::inode(path); } else if let Ok(s) = self.vfs.stat(path).await { i.ino = s.ino; i.mtime_ms = s.mtime_ms; i.atime_ms = s.atime_ms; i.mode = s.mode; } }
            File::PipeRead(pipe) | File::PipeWrite(pipe) | File::PipeBoth(pipe) => { i.kind = FdKind::Pipe; i.size = pipe.len() as u64; i.ino = Rc::as_ptr(pipe) as u64; if let Some((ino, mode)) = pipe.named { i.ino = ino; i.mode = Some(mode); } }
            File::Socket(s) => { i.kind = if s.packets.get() { FdKind::Packets } else { FdKind::Socket }; i.ino = Rc::as_ptr(s) as u64; }
            File::Datagram(s) => { i.kind = FdKind::Datagram; i.ino = Rc::as_ptr(s) as u64; }
            // Linux's numbers in the file system of these: 2 for the end of the screen, and the others from 3.
            File::Tty(t) => { i.kind = FdKind::Tty; i.ino = t.number.get() as u64 + 3; i.mode = Some(t.rights.get()); i.size = t.waiting(false) as u64; }
            File::Screen(t) => { i.kind = FdKind::Tty; i.ino = 2; i.mode = Some(0o666); i.size = t.waiting(true) as u64; }
            File::Window(_) => i.kind = FdKind::Window,
            File::Sound(_) => i.kind = FdKind::Sound,
            File::Event(e) => { i.kind = FdKind::Event; i.ino = e.ino; }
            File::Timer { .. } | File::Signals(_) | File::Epoll(_) => i.kind = FdKind::Event,
            File::Watcher(w) => { i.kind = FdKind::Watcher; i.size = w.len() as u64; }
            File::Made(_) => i.kind = FdKind::File,
            File::Spot(path) => {
                let s = self.vfs.look(path).await.ok();
                i.kind = match s.as_ref().map(|s| s.kind) { Some(NodeKind::Pipe) => FdKind::Pipe, Some(NodeKind::Socket) => FdKind::Socket, _ => FdKind::Link };
                if let Some(s) = s { i.size = s.size; i.mtime_ms = s.mtime_ms; i.atime_ms = s.atime_ms; i.ino = s.ino; i.mode = s.mode; i.links = s.links; }
            }
            // Linux's numbers of these devices.
            File::Null => i.ino = 3, File::Zero => i.ino = 5, File::Full => i.ino = 7, File::Random(n) => i.ino = *n as u64, File::Dsp(_) => i.ino = 14 << 8 | 3,
            File::Clipboard(_) => {}
        }
        Ok(Val::FdInfo(i))
    }

    pub(super) fn ready(&self, d: &Desc, want: Want) -> bool {
        match (&d.file, want) { (File::PipeRead(p), Want::Read) => !p.is_empty() || p.writer_gone(), (File::PipeBoth(p), Want::Read) => !p.is_empty(), (File::PipeBoth(p), Want::Write) => p.writable(), (File::PipeWrite(p), Want::Write) => p.writable(), (File::PipeWrite(p), Want::Read) => p.reader_gone(), (File::PipeRead(_), Want::Write) => false, (File::Tty(t), Want::Read) => t.readable(), (File::Tty(t), Want::Write) => t.writable(), (File::Screen(t), Want::Read) => t.has_printed() || t.deserted(), (File::Screen(t), Want::Write) => t.takes_keys(), (File::Window(w), Want::Read) => w.readable(), (File::Window(w), Want::Write) => w.writable(), (File::Watcher(w), Want::Read) => w.readable(), (File::Clipboard(c), Want::Read) => c.readable(), (File::Watcher(_), Want::Write) => false, (File::Sound(s), Want::Write) => s.writable(), (File::Dsp(s), Want::Write) => s.writable(), (File::Sound(_) | File::Dsp(_), Want::Read) => false, (File::Socket(s), Want::Read) => s.readable(), (File::Socket(s), Want::Write) => s.writable(), (File::Datagram(s), Want::Read) => s.readable(), (File::Event(e), Want::Read) => e.readable(), (File::Timer { timer, .. }, Want::Read) => timer.expired(self.clock.now_ms()) > 0, (File::Signals(s), Want::Read) => s.of.upgrade().is_some_and(|p| p.signals.pending() & s.set.get() != 0), (File::Epoll(e), Want::Read) => !e.events(self, 1, false).is_empty(), (File::Timer { .. } | File::Signals(_) | File::Epoll(_), Want::Write) => false, (File::Event(e), Want::Write) => e.writable(), _ => true }
    }
    /// Whether the other end of a pipe has gone. Someone who wants to read from the end for writing waits for just that.
    fn gone(d: &Desc) -> bool { match &d.file { File::PipeRead(p) => p.writer_gone(), File::PipeWrite(p) => p.reader_gone(), _ => false } }
    /// What `Req::Poll` adds about the other end.
    fn end_of(d: &Desc) -> u32 {
        let on = |b: bool, bit: u32| if b { bit } else { 0 };
        match &d.file { File::Tty(t) => return if t.is_hung_up() { usi::FAILED | usi::CUT } else { 0 }, File::Screen(t) => return on(t.deserted(), usi::CUT), _ => {} }
        let File::Socket(s) = &d.file else { return on(Self::gone(d), usi::GONE) };
        let (silent, cut) = s.ends();
        on(s.failed.get().is_some(), usi::FAILED) | on(silent, usi::SILENT) | on(cut, usi::CUT)
    }
    async fn poll(&self, p: &Proc, subs: Vec<(Fd, Want)>, timeout_ms: Option<f64>) -> Reply {
        let subs = subs.into_iter().map(|(fd, w)| Ok((p.fd(fd)?, w))).collect::<Result<Vec<_>>>()?;
        let timer = Rc::new((Cell::new(false), Waiters::default()));
        if let Some(ms) = timeout_ms { let t = timer.clone(); self.clock.after(ms.max(0.0), async move { t.0.set(true); t.1.wake(); }.boxed_local()); }
        let wait = poll_fn(|cx| {
            let ready: Vec<u32> = subs.iter().enumerate().filter(|(_, (d, w))| self.ready(d, *w)).map(|(i, (d, _))| i as u32 | Self::end_of(d)).collect();
            if !ready.is_empty() || timer.0.get() { return Poll::Ready(ready); }
            timer.1.add(cx.waker());
            for (d, _) in &subs { d.watch(cx); }
            Poll::Pending
        });
        self.interruptible(p, wait).await.map(Val::Ready)
    }

    // ---- Starting programs ----

    pub(super) fn room_for_worker(&self) -> Result<()> {
        let running: u32 = self.processes().iter().filter(|p| p.status.is_none() && p.ppid != 0).map(|p| p.threads).sum();
        if running < MAX_WORKERS { Ok(()) } else { Err(Error::new(Code::EAGAIN, "too many programs are running at once")) }
    }

    /// Whether the user may have one more process.
    pub(super) fn room_for_process(&self, p: &Proc) -> Result<()> {
        // Without a limit of its own, only how many can run at once counts.
        let Some(most) = p.limits.borrow().get(&NPROC).map(|l| l.0) else { return Ok(()) };
        if self.processes().iter().filter(|p| p.status.is_none()).count() as u64 >= most { return Err(Code::EAGAIN.into()); }
        Ok(())
    }

    pub(super) async fn find_program(&self, p: &Proc, name: &str, cwd: &str, env: &[(String, String)]) -> Result<String> {
        if name.contains('/') {
            return Ok(self.program(self.vfs.follow(&absolute(cwd, name), true, usr)?).await);
        }
        let dirs = env.iter().find(|(k, _)| k == "PATH").map_or("", |(_, v)| v.as_str());
        for dir in dirs.split(':').filter(|d| !d.is_empty()) {
            let Ok(path) = self.vfs.follow(&absolute(cwd, &format!("{dir}/{name}")), true, usr) else { continue };
            let path = self.program(path).await;
            if p.allowed(&path, false) && self.vfs.look(&path).await.is_ok_and(|s| s.kind == NodeKind::File) { return Ok(path); }
        }
        Err(Error::new(Code::ENOENT, format!("{name}: command not found")))
    }
    /// What kind of program this file is. That is remembered as long as its time and size stay the same: the browser takes long to open a file.
    async fn kind_of(&self, path: &str) -> Result<Program> {
        let s = self.vfs.look(path).await.ok();
        if let (Some(s), Some((t, n, kind))) = (&s, self.heads.borrow().get(path)) && (*t, *n) == (s.mtime_ms, s.size) { return Ok(kind.clone()); }
        let node = match self.vfs.open(path, OpenFlags { read: true, ..OpenFlags::default() }).await { Err(e) if e.code == Code::EISDIR => return Err(Error::new(Code::EACCES, format!("{path}: is a directory"))), r => r? };
        let head = self.vfs.read(&node, 0, 512).await;
        self.vfs.release(node);
        let head = head?;
        // Neither its contents nor its mode say that it is a program.
        let looks = exec::looks_like_program(&head);
        if !looks && self.vfs.stat(path).await?.mode.is_none() { return Err(Error::new(Code::EACCES, path)); }
        let kind = exec::identify(path, &head)?;
        if let Some(s) = s.filter(|_| looks) {
            let mut heads = self.heads.borrow_mut();
            if heads.len() >= 512 { heads.clear(); }
            heads.insert(path.into(), (s.mtime_ms, s.size, kind.clone()));
        }
        Ok(kind)
    }
    /// Follows `#!` lines to a WASM file. Returns its path and the final arguments.
    /// `script` is the name a script sees, if not the one it was started by.
    pub(super) async fn resolve_program(&self, p: &Proc, mut path: String, mut argv: Vec<String>, env: &[(String, String)], mut script: Option<String>) -> Result<(String, Vec<String>)> {
        for _ in 0..5 {
            self.check(p, &path, false).await?; self.may(p, &path, 1).await?;
            match self.kind_of(&path).await? {
                Program::Wasm => return Ok((path, argv)),
                Program::Applet(target) => {
                    // A program of many chooses by this name.
                    if path::basename(&argv[0]) != path::basename(&path) { argv[0] = path::basename(&path).into(); }
                    path = self.vfs.follow(&absolute("/", &target), true, usr)?; }
                Program::Script(interpreter, arg) => {
                    let rest = argv.split_off(1);
                    // The script sees the name it was started by, unless it was found through PATH.
                    let started_by = argv.pop().filter(|n| n.contains('/')).unwrap_or(path.clone());
                    let script = script.take().unwrap_or(started_by);
                    let found = async |path: &str| self.vfs.look(path).await.is_ok();
                    let (name, arg, at) = match (self.find_program(p, &format!("/{interpreter}"), "/", env).await?, arg) {
                        (at, arg) if found(&at).await => (interpreter, arg, at),
                        (at, Some(arg)) if at.ends_with("/bin/env") && !arg.contains(' ') => { let at = self.find_program(p, &arg, "/", env).await?; (arg, None, at) }
                        _ => return Err(Error::new(Code::ENOENT, format!("{path} needs {interpreter}"))),
                    };
                    argv = [name].into_iter().chain(arg).chain([script]).chain(rest).collect();
                    path = at;
                }
            }
        }
        Err(Error::new(Code::ELOOP, path))
    }
    pub(super) async fn module(&self, path: &str) -> Result<(Module, Rc<ModuleInfo>)> {
        let s = self.vfs.look(path).await?;
        if let Some((t, n, m, i)) = self.modules.borrow().get(path) && *t == s.mtime_ms && *n == s.size { return Ok((m.clone(), i.clone())); }
        let node = self.vfs.open(path, OpenFlags { read: true, ..OpenFlags::default() }).await?;
        let bytes = self.vfs.read(&node, 0, usize::MAX).await;
        self.vfs.release(node);
        let mut bytes = bytes?;
        let info = Rc::new(inspect(&bytes));
        usi::module::own_variables(&mut bytes);
        let module = self.host.compile(bytes).await.map_err(|e| Error::new(e.code, format!("{path}: {}", e.detail)))?;
        let mut cache = self.modules.borrow_mut();
        if cache.len() >= 32 { cache.clear(); }
        cache.insert(path.into(), (s.mtime_ms, s.size, module.clone(), info.clone()));
        Ok((module, info))
    }
    /// The directories a program gets, with their descriptors.
    pub(super) async fn preopens(&self, given: Option<Vec<(String, String)>>, cwd: &str, info: &ModuleInfo) -> Result<Vec<(Fd, Rc<Desc>)>> {
        let list = match given {
            Some(p) => p,
            // Linux's paths start at the root by themselves.
            None if info.linux => vec![],
            None if info.enters_cwd => vec![("/".into(), "/".into())],
            // wasi-libc drops the leading "/" from paths, so for unaware programs each top-level directory is passed
            // separately. A relative path starting with such a name is still taken as absolute (ADR 0001).
            None => self.vfs.readdir("/").await?.into_iter().filter(|e| matches!(e.kind, NodeKind::Dir | NodeKind::Link) && !e.name.starts_with('.')).map(|e| format!("/{}", e.name))
                // These are nowhere on the disk.
                .chain(["/dev", "/proc", "/sys"].map(String::from)).map(|p| (p.clone(), p)).chain([(".".into(), cwd.to_string())]).collect(),
        };
        let first = if info.high_preopens { usi::PREOPENS } else { 3 };
        list.into_iter().zip(first..).map(|((name, p), fd)| Ok((fd, self.desc(File::Dir { path: RefCell::new(self.vfs.follow(&p, true, |p| p)?), preopen: Some(name) }, FdFlags { read: true, ..FdFlags::default() }, (0, 0))))).collect()
    }
    /// The working directory, as the C library of a program looks at it first of all.
    pub(super) async fn finds(&self, p: &Rc<Proc>, cwd: &str, info: &ModuleInfo) -> Option<(At, usi::Stat, usi::Changes)> {
        if !info.enters_cwd || !info.high_preopens || cwd == "/" { return None; }
        let Ok(Val::Looked { found: Ok(s), since: Some(since) }) = Box::pin(self.dispatch(p, Req::Look { at: cwd.into(), follow: true }, None)).await else { return None };
        Some((At { dir: Some(usi::PREOPENS), path: cwd.trim_start_matches('/').into() }, s, since))
    }
    pub(super) async fn spawn(&self, parent: &Proc, args: SpawnArgs, given: BTreeMap<Fd, Rc<Desc>>) -> Result<Pid> {
        let name = args.argv.first().filter(|a| !a.is_empty()).ok_or(Error::new(Code::EINVAL, "no program given"))?.clone();
        let cwd = self.vfs.follow(&absolute(&parent.cwd.borrow(), args.cwd.as_deref().unwrap_or(".")), true, usr)?;
        // Who may see less is told nothing here.
        let fewer = args.grants.is_some();
        let grants = match args.grants {
            None => parent.grants.borrow().clone(),
            Some(g) => {
                let g = g.into_iter().map(|g| Ok(Grant { path: self.vfs.follow(&g.path, true, usr)?, ..g })).collect::<Result<Vec<_>>>()?;
                if let Some(bad) = g.iter().find(|g| !parent.grants.borrow().iter().any(|own| path::within(&g.path, &own.path) && (own.access == Access::ReadWrite || g.access == Access::ReadOnly))) { return Err(Error::new(Code::EPERM, format!("cannot grant access to {}", bad.path))); }
                g
            }
        };
        let mut env = args.env.unwrap_or_else(|| parent.env.borrow().clone());
        let path = self.find_program(parent, &name, &cwd, &env).await?;
        parent.may_pass(&args.argv, &env)?;
        let (path, argv) = self.resolve_program(parent, path, args.argv, &env, None).await?;
        let (module, info) = self.module(&path).await?;
        if info.shared_memory.is_some() && !self.host.threads() { return Err(Error::new(Code::ENOEXEC, format!("{path}: this program uses threads, which need the multithreaded build of URE"))); }
        working_directory(&mut env, &cwd, &info);
        let preopens = self.preopens(args.preopens, &cwd, &info).await?;
        let there = match self.proc(parent.pid) { Some(q) if !fewer => self.finds(&q, &cwd, &info).await, _ => None };
        let session = (parent.ppid != 0).then_some(parent.session);
        self.room_for_worker()?;
        self.room_for_process(parent)?;
        let p = self.add(parent.pid, session, argv.clone(), env.clone(), cwd, grants);
        if parent.ppid != 0 { p.group.set(parent.group.get()); p.sid.set(parent.sid.get()); p.umask.set(parent.umask.get()); p.nice.set(parent.nice.get()); p.policy.set(parent.policy.get() & !RESET_ON_FORK); *p.processors.borrow_mut() = parent.processors.borrow().clone(); p.max_fds.set(parent.max_fds.get()); *p.limits.borrow_mut() = parent.limits.borrow().clone(); *p.terminal.borrow_mut() = parent.terminal.borrow().clone(); }
        *p.program.borrow_mut() = Some((module.clone(), info.clone()));
        *p.exe.borrow_mut() = path;
        {
            let mut fds = p.fds.borrow_mut();
            fds.extend(given);
            fds.extend(preopens);
        }
        match self.host.start(ProcessInit { booted_ms: self.booted_ms, pid: p.pid, argv, env, thread: None, shared_memory: info.shared_memory, fork: None, begin: p.begin(there) }, &module, None) {
            Ok(w) => { *p.worker.borrow_mut() = Some(w); self.computes(&p); }
            Err(e) => { self.finish(&p, ExitStatus { code: 126, signal: None, error: Some(e.to_string()) }); return Err(e); }
        }
        self.host.changed();
        Ok(p.pid)
    }
}
