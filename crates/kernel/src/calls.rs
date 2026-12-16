//! The system calls themselves.
use super::*;
use exec::Program;
use futures::{FutureExt, pin_mut, select_biased};
use std::future::{Future, poll_fn};
use std::task::Poll;
use usi::{At, FdInfo, FdKind, NodeKind, OpenFlags, Want, Whence};

const MAX_FDS: usize = 1024;
/// Programs and threads running at once. Every WASM memory reserves gigabytes of address space, of which browsers allow
/// about a terabyte: Chrome 158 fails at the 62nd program.
const MAX_WORKERS: u32 = 56;
const MAX_WINDOWS: usize = 16;
const PIPE_SIZE: usize = 64 << 10;

fn window(p: &Proc, fd: Fd) -> Result<Rc<Window>> { match &p.fd(fd)?.file { File::Window(w) => Ok(w.clone()), _ => Err(Error::new(Code::EINVAL, "not a window")) } }

/// A resolved path. `must_be_dir` records a trailing slash.
struct Place { path: String, must_be_dir: bool }

impl Proc {
    fn resolve(&self, at: &At) -> Result<Place> {
        if at.path.is_empty() {
            return match at.dir.map(|fd| self.fd(fd)).transpose()?.as_deref().map(|d| &d.file) {
                Some(File::Node(n)) => n.path().map(|path| Place { path, must_be_dir: false }).ok_or(Code::ENOENT.into()),
                Some(File::Dir { path, .. }) => Ok(Place { path: path.clone(), must_be_dir: false }),
                _ => Err(Code::ENOENT.into()),
            };
        }
        let path = match at.dir {
            None => path::resolve(&self.cwd.borrow(), &at.path)?,
            Some(fd) => match &self.fd(fd)?.file { File::Dir { path, .. } => path::beneath(path, &at.path)?, _ => return Err(Code::ENOTDIR.into()) },
        };
        // Two programs that others expect at fixed places, also when they only look whether they exist.
        let path = match path.as_str() { "/bin/sh" => "/system/bin/sh".into(), "/usr/bin/env" => "/system/bin/env".into(), _ => path };
        Ok(Place { path, must_be_dir: at.path.ends_with('/') || at.path.ends_with("/.") })
    }
    fn add_fd(&self, d: Rc<Desc>) -> Result<Fd> {
        let mut fds = self.fds.borrow_mut();
        if fds.len() >= MAX_FDS { return Err(Code::EMFILE.into()); }
        let fd = (0..).find(|n| !fds.contains_key(n)).unwrap_or(0);
        fds.insert(fd, d);
        Ok(fd)
    }
}

impl Kernel {
    fn desc(&self, file: File, flags: FdFlags, rights: (u64, u64)) -> Rc<Desc> { Rc::new(Desc { file, pos: Cell::new(0), flags: Cell::new(flags), rights: Cell::new(rights), vfs: self.vfs.clone() }) }
    async fn interruptible<T>(&self, p: &Proc, f: impl Future<Output = T>) -> Result<T> {
        let f = f.fuse();
        let dead = p.changed.until(|| (!p.alive()).then_some(())).fuse();
        pin_mut!(f, dead);
        select_biased! { _ = dead => Err(Code::EINTR.into()), v = f => Ok(v) }
    }

    pub(super) async fn dispatch(&self, p: &Rc<Proc>, req: Req, attached: Option<Box<dyn Any>>) -> Reply {
        let v = &self.vfs;
        match req {
            Req::Version => Ok(Val::Version(usi::VERSION.0, usi::VERSION.1)),
            Req::Open { at, flags } => self.open(p, at, flags).await,
            Req::Close { fd } => { let d = p.fds.borrow_mut().remove(&fd); d.map(|_| Val::Unit).ok_or(Code::EBADF.into()) }
            Req::Read { fd, len, at } => self.read(p, fd, (len as usize).min(usi::MAX_IO), at).await.map(Val::Data),
            Req::Write { fd, data, at } => self.write(p, fd, &data, at).await,
            Req::Seek { fd, offset, whence } => {
                let d = p.fd(fd)?;
                let File::Node(n) = &d.file else { return Err(if matches!(d.file, File::Dir { .. }) { Code::EBADF } else { Code::ESPIPE }.into()) };
                let base = match whence { Whence::Set => 0, Whence::Cur => d.pos.get(), Whence::End => n.size() };
                let to = base.checked_add_signed(offset).filter(|t| *t <= i64::MAX as u64).ok_or(Code::EINVAL)?;
                d.pos.set(to);
                Ok(Val::Num(to))
            }
            Req::FdInfo { fd } => self.fd_info(p, fd).await,
            Req::SetFdFlags { fd, append, nonblock } => { let d = p.fd(fd)?; d.flags.set(FdFlags { append, nonblock, ..d.flags.get() }); Ok(Val::Unit) }
            Req::SetRights { fd, rights } => { let d = p.fd(fd)?; let mut f = d.flags.get(); f.read &= rights.0 & usi::RIGHT_READ != 0; f.write &= rights.0 & usi::RIGHT_WRITE != 0; d.flags.set(f); d.rights.set(rights); Ok(Val::Unit) }
            Req::Truncate { fd, size } => { let d = p.fd(fd)?; match &d.file { File::Node(n) if d.flags.get().write => unit(v.truncate(n, size).await), _ => Err(Code::EINVAL.into()) } }
            Req::Sync { fd: None } => unit(v.sync().await),
            Req::Sync { fd: Some(fd) } => match &p.fd(fd)?.file { File::Node(n) => unit(v.sync_node(n).await), File::Dir { .. } => Ok(Val::Unit), _ => Err(Code::EINVAL.into()) },
            Req::Renumber { from, to } => { let d = p.fd(from)?; p.fd(to)?; if from != to { let old = { let mut f = p.fds.borrow_mut(); f.remove(&from); f.insert(to, d) }; drop(old); } Ok(Val::Unit) }
            Req::Poll { subs, timeout_ms } => self.poll(p, subs, timeout_ms).await,
            Req::Stat { at } => {
                let w = p.resolve(&at)?;
                if w.path == "/dev/null" { return Ok(Val::Stat(usi::Stat { kind: NodeKind::File, size: 0, mtime_ms: 0.0, ino: u64::MAX })); }
                p.check(&w.path, false)?;
                let s = v.stat(&w.path).await?;
                if w.must_be_dir && s.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); }
                Ok(Val::Stat(s))
            }
            Req::Readdir { fd } => match &p.fd(fd)?.file { File::Dir { path, .. } => { p.check(path, false)?; v.readdir(path).await.map(Val::Entries) } _ => Err(Code::ENOTDIR.into()) },
            Req::Mkdir { at } => { let w = p.resolve(&at)?; p.check(&w.path, true)?; unit(v.mkdir(&w.path).await) }
            Req::Rmdir { at } => { let w = p.resolve(&at)?; p.check(&w.path, true)?; unit(v.rmdir(&w.path).await) }
            Req::Unlink { at } => { let w = p.resolve(&at)?; p.check(&w.path, true)?; if w.must_be_dir && v.stat(&w.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); } unit(v.unlink(&w.path).await) }
            Req::Rename { from, to } => {
                let (a, b) = (p.resolve(&from)?, p.resolve(&to)?);
                p.check(&a.path, true)?; p.check(&b.path, true)?;
                if (a.must_be_dir || b.must_be_dir) && v.stat(&a.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, a.path)); }
                unit(v.rename(&a.path, &b.path).await)
            }
            Req::SetTime { at, mtime_ms } => { let w = p.resolve(&at)?; p.check(&w.path, true)?; unit(v.set_time(&w.path, mtime_ms).await) }
            Req::Chdir { path } => { let w = p.resolve(&At { dir: None, path })?; p.check(&w.path, false)?; if v.stat(&w.path).await?.kind != NodeKind::Dir { return Err(Error::new(Code::ENOTDIR, w.path)); } *p.cwd.borrow_mut() = w.path; Ok(Val::Unit) }
            Req::Getcwd => Ok(Val::Text(p.cwd.borrow().clone())),
            Req::Pipe => {
                let pipe = Pipe::new(PIPE_SIZE);
                let r = p.add_fd(self.desc(File::PipeRead(pipe.clone()), FdFlags { read: true, ..FdFlags::default() }, (0, 0)))?;
                Ok(Val::Fds(r, p.add_fd(self.desc(File::PipeWrite(pipe), FdFlags { write: true, ..FdFlags::default() }, (0, 0)))?))
            }
            Req::Spawn(args) => {
                let stdio = match args.stdio { Some([a, b, c]) => [p.fd(a)?, p.fd(b)?, p.fd(c)?], None => { let get = |fd| p.fd(fd).unwrap_or_else(|_| self.desc(File::Null, FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0))); [get(0), get(1), get(2)] } };
                self.spawn(p, args, Some(stdio)).await.map(|pid| Val::Num(pid as u64))
            }
            Req::Wait { pid } => {
                let child = self.proc(pid).filter(|c| c.ppid == p.pid).ok_or(Code::ECHILD)?;
                self.interruptible(p, child.changed.until(|| child.status.borrow().clone())).await.map(Val::Status)
            }
            Req::Kill { pid, signal } => {
                let target = self.proc(pid).filter(|t| t.alive()).ok_or_else(|| Error::new(Code::ESRCH, pid.to_string()))?;
                if p.ppid != 0 && target.session != p.session { return Err(Error::new(Code::EPERM, "the process belongs to another terminal")); }
                if target.ppid == 0 { return Err(Error::new(Code::EPERM, "this is the desktop")); }
                self.signal(&target, signal);
                Ok(Val::Unit)
            }
            Req::Ps => Ok(Val::Procs(self.processes())),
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
                w.as_ref().ok_or(Code::ENOTSUP)?.start_thread(ProcessInit { pid: p.pid, argv: p.argv.clone(), env: p.env.clone(), thread: Some((tid, arg)), shared_memory: None })?;
                p.threads.set(p.threads.get() + 1);
                Ok(Val::Num(tid as u64))
            }
            Req::WindowOpen { title, width, height } => {
                let w = {
                    let mut all = self.windows.borrow_mut();
                    all.retain(|_, w| w.strong_count() > 0);
                    if all.values().filter_map(Weak::upgrade).filter(|w| w.pid == p.pid).count() >= MAX_WINDOWS { return Err(Error::new(Code::EMFILE, "too many windows")); }
                    let id = self.next_window.replace(self.next_window.get() + 1);
                    let w = Window::open(id, p.pid, title, (width, height), self.host.clone())?;
                    all.insert(id, Rc::downgrade(&w));
                    w
                };
                Ok(Val::Num(p.add_fd(self.desc(File::Window(w), FdFlags::default(), (0, 0)))? as u64))
            }
            Req::WindowTitle { fd, title } => { window(p, fd)?.set_title(title); Ok(Val::Unit) }
            Req::WindowPresent { fd, width, height } => { let w = window(p, fd)?; let pixels = attached.ok_or(Code::EINVAL)?; self.interruptible(p, w.present((width, height), pixels)).await?.map(|_| Val::Unit) }
            Req::WindowEvent { fd } => Ok(Val::WindowEvent(window(p, fd)?.next())),
            Req::Dup { fd, to } => {
                let d = p.fd(fd)?;
                let Some(to) = to else { return Ok(Val::Num(p.add_fd(d)? as u64)) };
                if to as usize >= MAX_FDS { return Err(Code::EBADF.into()); }
                let old = p.fds.borrow_mut().insert(to, d);
                drop(old);
                Ok(Val::Num(to as u64))
            }
            Req::WaitAny { pids, block } => {
                if pids.is_empty() { return Err(Code::ECHILD.into()); }
                let children = pids.iter().map(|q| self.proc(*q).filter(|c| c.ppid == p.pid).ok_or(Code::ECHILD)).collect::<Result<Vec<_>, _>>()?;
                let ended = || children.iter().find_map(|c| c.status.borrow().clone().map(|s| (c.pid, s)));
                if !block { return Ok(Val::Child(ended())); }
                let wait = poll_fn(|cx| match ended() { Some(e) => Poll::Ready(e), None => { for c in &children { c.changed.add(cx.waker()); } Poll::Pending } });
                self.interruptible(p, wait).await.map(|e| Val::Child(Some(e)))
            }
            Req::Getpid => Ok(Val::Num(p.pid as u64)),
            Req::ReadLine { fd, len } => {
                let (d, len) = (p.fd(fd)?, (len as usize).min(usi::MAX_IO));
                match &d.file {
                    File::PipeRead(pipe) => self.interruptible(p, pipe.read_line(len)).await.map(Val::Data),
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
            Req::ThreadDone => { p.threads.set(p.threads.get().saturating_sub(1)); Ok(Val::Unit) }
        }
    }
    fn tty(&self, p: &Proc, fd: Fd) -> Result<Rc<Tty>> { match &p.fd(fd)?.file { File::Tty(t) => Ok(t.clone()), _ => Err(Code::ENOTTY.into()) } }

    async fn open(&self, p: &Proc, at: At, f: OpenFlags) -> Reply {
        let w = p.resolve(&at)?;
        let flags = FdFlags { read: f.read, write: f.write, append: f.append, nonblock: f.nonblock };
        if w.path == "/dev/null" { return Ok(Val::Num(p.add_fd(self.desc(File::Null, flags, f.rights))? as u64)); }
        p.check(&w.path, f.write || f.create || f.truncate)?;
        let dir = |path| File::Dir { path, preopen: None };
        let file = if f.directory || w.must_be_dir {
            let writes = f.write || f.create || f.truncate;
            match self.vfs.stat(&w.path).await {
                Ok(_) if f.create && f.exclusive => return Err(Error::new(Code::EEXIST, w.path)),
                Ok(s) if s.kind == NodeKind::File => return Err(Error::new(Code::ENOTDIR, w.path)),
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
        // From here the descriptor owns the node, so an error closes it again.
        let d = self.desc(file, flags, f.rights);
        Ok(Val::Num(p.add_fd(d)? as u64))
    }
    async fn read(&self, p: &Proc, fd: Fd, len: usize, at: Option<u64>) -> Result<Vec<u8>> {
        let d = p.fd(fd)?;
        if !matches!(d.file, File::Dir { .. }) && !d.flags.get().read { return Err(Code::EBADF.into()); }
        if at.is_some() && matches!(d.file, File::PipeRead(_) | File::Tty(_)) { return Err(Code::ESPIPE.into()); }
        let idle = d.flags.get().nonblock && !self.ready(&d, Want::Read);
        match &d.file {
            File::Node(n) => { let b = self.vfs.read(n, at.unwrap_or(d.pos.get()), len).await?; if at.is_none() { d.pos.set(d.pos.get() + b.len() as u64); } Ok(b) }
            File::Dir { .. } => Err(Code::EISDIR.into()),
            _ if idle => Err(Code::EAGAIN.into()),
            File::PipeRead(pipe) => self.interruptible(p, pipe.read(len)).await,
            File::Tty(t) => self.interruptible(p, t.read(len)).await,
            File::Null => Ok(vec![]),
            File::Window(_) => Err(Code::EINVAL.into()),
            File::PipeWrite(_) => Err(Code::EBADF.into()),
        }
    }
    async fn write(&self, p: &Proc, fd: Fd, data: &[u8], at: Option<u64>) -> Reply {
        let d = p.fd(fd)?;
        if !d.flags.get().write { return Err(Code::EBADF.into()); }
        match &d.file {
            File::Node(n) => {
                let pos = if at.is_none() && d.flags.get().append { None } else { Some(at.unwrap_or(d.pos.get())) };
                let end = self.vfs.write(n, pos, data).await?;
                if at.is_none() { d.pos.set(end); }
            }
            File::PipeWrite(pipe) => if let Err(e) = self.interruptible(p, pipe.write(data)).await? {
                // As on Unix, writing to a pipe nobody reads ends the program quietly (`yes | head`).
                if p.ppid != 0 { self.signal(p, Signal::Pipe); }
                return Err(e);
            },
            File::Tty(t) => self.interruptible(p, t.write(data)).await??,
            File::Null => {}
            File::Dir { .. } | File::PipeRead(_) | File::Window(_) => return Err(Code::EBADF.into()),
        }
        Ok(Val::Num(data.len() as u64))
    }
    async fn fd_info(&self, p: &Proc, fd: Fd) -> Reply {
        let d = p.fd(fd)?;
        let mut i = FdInfo { kind: FdKind::Null, size: 0, mtime_ms: 0.0, ino: 0, flags: d.flags.get(), rights: d.rights.get(), preopen: None };
        match &d.file {
            File::Node(n) => { let s = self.vfs.stat_open(n); i.kind = FdKind::File; i.size = s.size; i.mtime_ms = s.mtime_ms; i.ino = s.ino; }
            File::Dir { path, preopen } => { i.kind = FdKind::Dir; i.preopen = preopen.clone(); if let Ok(s) = self.vfs.stat(path).await { i.ino = s.ino; i.mtime_ms = s.mtime_ms; } }
            File::PipeRead(pipe) | File::PipeWrite(pipe) => { i.kind = FdKind::Pipe; i.size = pipe.len() as u64; }
            File::Tty(_) => i.kind = FdKind::Tty,
            File::Window(_) => i.kind = FdKind::Window,
            File::Null => {}
        }
        Ok(Val::FdInfo(i))
    }

    fn ready(&self, d: &Desc, want: Want) -> bool {
        match (&d.file, want) { (File::PipeRead(p), Want::Read) => p.readable(), (File::PipeWrite(p), Want::Write) => p.writable(), (File::Tty(t), Want::Read) => t.readable(), (File::Tty(t), Want::Write) => t.writable(), (File::Window(w), Want::Read) => w.readable(), _ => true }
    }
    async fn poll(&self, p: &Proc, subs: Vec<(Fd, Want)>, timeout_ms: Option<f64>) -> Reply {
        let subs = subs.into_iter().map(|(fd, w)| Ok((p.fd(fd)?, w))).collect::<Result<Vec<_>>>()?;
        let timer = Rc::new((Cell::new(false), Waiters::default()));
        if let Some(ms) = timeout_ms { let t = timer.clone(); self.clock.after(ms.max(0.0), async move { t.0.set(true); t.1.wake(); }.boxed_local()); }
        let wait = poll_fn(|cx| {
            let ready: Vec<u32> = subs.iter().enumerate().filter(|(_, (d, w))| self.ready(d, *w)).map(|(i, _)| i as u32).collect();
            if !ready.is_empty() || timer.0.get() { return Poll::Ready(ready); }
            timer.1.add(cx.waker());
            for (d, _) in &subs { match &d.file { File::PipeRead(p) | File::PipeWrite(p) => p.changed.add(cx.waker()), File::Tty(t) => t.changed.add(cx.waker()), File::Window(w) => w.changed.add(cx.waker()), _ => {} } }
            Poll::Pending
        });
        self.interruptible(p, wait).await.map(Val::Ready)
    }

    // ---- Starting programs ----

    fn room_for_worker(&self) -> Result<()> {
        let running: u32 = self.processes().iter().filter(|p| p.status.is_none() && p.ppid != 0).map(|p| p.threads).sum();
        if running < MAX_WORKERS { Ok(()) } else { Err(Error::new(Code::EAGAIN, "too many programs are running at once")) }
    }

    async fn find_program(&self, p: &Proc, name: &str, cwd: &str, env: &[(String, String)]) -> Result<String> {
        if name.contains('/') {
            let path = path::resolve(cwd, name)?;
            // Programs and scripts expect some others in fixed places, which a URE folder does not have.
            if let Some(n) = path.strip_prefix("/usr/bin/").or(path.strip_prefix("/bin/")) && self.vfs.stat(&path).await.is_err() {
                for dir in ["/usr/bin", "/system/bin"] { let ours = format!("{dir}/{n}"); if self.vfs.stat(&ours).await.is_ok() { return Ok(ours); } }
            }
            return Ok(path);
        }
        let dirs = env.iter().find(|(k, _)| k == "PATH").map_or("", |(_, v)| v.as_str());
        for dir in dirs.split(':').filter(|d| !d.is_empty()) {
            let path = path::resolve(cwd, &format!("{dir}/{name}"))?;
            if p.allowed(&path, false) && self.vfs.stat(&path).await.is_ok_and(|s| s.kind == NodeKind::File) { return Ok(path); }
        }
        Err(Error::new(Code::ENOENT, format!("{name}: command not found")))
    }
    /// Follows `#!` lines to a WASM file. Returns its path and the final arguments.
    async fn resolve_program(&self, p: &Proc, mut path: String, mut argv: Vec<String>, env: &[(String, String)]) -> Result<(String, Vec<String>)> {
        for _ in 0..5 {
            p.check(&path, false)?;
            let node = match self.vfs.open(&path, OpenFlags { read: true, ..OpenFlags::default() }).await { Err(e) if e.code == Code::EISDIR => return Err(Error::new(Code::EACCES, format!("{path}: is a directory"))), r => r? };
            let head = self.vfs.read(&node, 0, 512).await;
            self.vfs.release(node);
            match exec::identify(&path, &head?)? {
                Program::Wasm => return Ok((path, argv)),
                Program::Applet(target) => { argv[0] = path::basename(&path).into(); path = path::resolve("/", &target)?; }
                Program::Script(interpreter, arg) => {
                    let rest = argv.split_off(1);
                    // The script sees the name it was started by, unless it was found through PATH.
                    let script = argv.pop().filter(|n| n.contains('/')).unwrap_or(path.clone());
                    let found = async |path: &str| self.vfs.stat(path).await.is_ok();
                    let (name, arg, at) = match (self.find_program(p, &format!("/{interpreter}"), "/", env).await?, arg) {
                        (at, arg) if found(&at).await => (interpreter, arg, at),
                        (at, Some(arg)) if at == "/usr/bin/env" && !arg.contains(' ') => { let at = self.find_program(p, &arg, "/", env).await?; (arg, None, at) }
                        _ => return Err(Error::new(Code::ENOENT, format!("{path} needs {interpreter}"))),
                    };
                    argv = [name].into_iter().chain(arg).chain([script]).chain(rest).collect();
                    path = at;
                }
            }
        }
        Err(Error::new(Code::ELOOP, path))
    }
    async fn module(&self, path: &str) -> Result<(Module, Rc<ModuleInfo>)> {
        let s = self.vfs.stat(path).await?;
        if let Some((t, n, m, i)) = self.modules.borrow().get(path) && *t == s.mtime_ms && *n == s.size { return Ok((m.clone(), i.clone())); }
        let node = self.vfs.open(path, OpenFlags { read: true, ..OpenFlags::default() }).await?;
        let bytes = self.vfs.read(&node, 0, usize::MAX).await;
        self.vfs.release(node);
        let bytes = bytes?;
        let info = Rc::new(inspect(&bytes));
        let module = self.host.compile(bytes).await.map_err(|e| Error::new(e.code, format!("{path}: {}", e.detail)))?;
        let mut cache = self.modules.borrow_mut();
        if cache.len() >= 32 { cache.clear(); }
        cache.insert(path.into(), (s.mtime_ms, s.size, module.clone(), info.clone()));
        Ok((module, info))
    }
    pub(super) async fn spawn(&self, parent: &Proc, args: SpawnArgs, stdio: Option<[Rc<Desc>; 3]>) -> Result<Pid> {
        let name = args.argv.first().filter(|a| !a.is_empty()).ok_or(Error::new(Code::EINVAL, "no program given"))?.clone();
        let cwd = path::resolve(&parent.cwd.borrow(), args.cwd.as_deref().unwrap_or("."))?;
        let grants = match args.grants {
            None => parent.grants.borrow().clone(),
            Some(g) => {
                let g = g.into_iter().map(|g| Ok(Grant { path: path::normalize(&g.path)?, ..g })).collect::<Result<Vec<_>>>()?;
                if let Some(bad) = g.iter().find(|g| !parent.grants.borrow().iter().any(|own| path::within(&g.path, &own.path) && (own.access == Access::ReadWrite || g.access == Access::ReadOnly))) { return Err(Error::new(Code::EPERM, format!("cannot grant access to {}", bad.path))); }
                g
            }
        };
        let mut env = args.env.unwrap_or_else(|| parent.env.clone());
        let path = self.find_program(parent, &name, &cwd, &env).await?;
        let (path, argv) = self.resolve_program(parent, path, args.argv, &env).await?;
        let (module, info) = self.module(&path).await?;
        if info.shared_memory.is_some() && !self.host.threads() { return Err(Error::new(Code::ENOEXEC, format!("{path}: this program uses threads, which need the multithreaded build of URE"))); }
        // Programs that enter $PWD need it; others get exactly the environment they were given.
        let had_pwd = env.iter().any(|(k, _)| k == "PWD");
        env.retain(|(k, _)| k != "PWD");
        if had_pwd || info.enters_cwd { env.push(("PWD".into(), cwd.clone())); }
        let preopens = match args.preopens {
            Some(p) => p,
            None if info.enters_cwd => vec![("/".into(), "/".into())],
            // wasi-libc drops the leading "/" from paths, so for unaware programs each top-level directory is passed
            // separately. A relative path starting with such a name is still taken as absolute (ADR 0001).
            None => self.vfs.readdir("/").await?.into_iter().filter(|e| e.kind == NodeKind::Dir && !e.name.starts_with('.')).map(|e| format!("/{}", e.name)).map(|p| (p.clone(), p)).chain([(".".into(), cwd.clone())]).collect(),
        };
        let preopens = preopens.into_iter().map(|(n, p)| Ok((n, path::normalize(&p)?))).collect::<Result<Vec<_>>>()?;
        let session = (parent.ppid != 0).then_some(parent.session);
        self.room_for_worker()?;
        let p = self.add(parent.pid, session, argv.clone(), env.clone(), cwd, grants);
        {
            let mut fds = p.fds.borrow_mut();
            for (i, d) in stdio.into_iter().flatten().enumerate() { fds.insert(i as Fd, d); }
            for (i, (name, path)) in preopens.into_iter().enumerate() { fds.insert(3 + i as Fd, self.desc(File::Dir { path, preopen: Some(name) }, FdFlags { read: true, ..FdFlags::default() }, (0, 0))); }
        }
        match self.host.start(ProcessInit { pid: p.pid, argv, env, thread: None, shared_memory: info.shared_memory }, &module) {
            Ok(w) => *p.worker.borrow_mut() = Some(w),
            Err(e) => { self.finish(&p, ExitStatus { code: 126, signal: None, error: Some(e.to_string()) }); return Err(e); }
        }
        self.host.changed();
        Ok(p.pid)
    }
}
