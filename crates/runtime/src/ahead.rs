//! Answers to what a program asks next, without asking the kernel (ADR 0039).
//!
//! Most files are opened, looked at, read to the end and closed, with nothing in between. The kernel sends a small file's bytes along with
//! its descriptor, and what follows is answered here. That holds only while the program hears nothing else from the kernel: then
//! nobody can tell that a change made since should have been seen. What the kernel must know goes along with the next request.
//!
//! The same goes for a large file that a program reads from front to back in small pieces: from the second piece on, more comes along.
use std::collections::{BTreeSet, HashMap};
use usi::{AHEAD_MAX, At, Changes, Code, Error, Fd, FdInfo, OpenFlags, Reply, Req, Val, Whence};

/// A program that waits before it reads may expect to find what others have written meanwhile.
const BELIEVED_MS: f64 = 50.0;
/// For how long what was seen is believed although nothing seems to have changed. The browser cannot tell of everything.
const SEEN_MS: f64 = 10_000.0;
const SEEN_MAX: usize = 20_000;
/// How much is gathered of what a program writes byte by byte.
const GATHERED_MAX: usize = 16 << 10;

/// Whoever reads so much at once needs no help.
const PIECE_MAX: u32 = 64 << 10;
/// About how much comes along with a piece.
const RUN: u32 = 256 << 10;

/// The open file that the program is busy with. `data` is what is in it from `from` on, up to its end if it is `whole`.
struct Near { fd: Fd, info: Option<FdInfo>, data: Option<Vec<u8>>, from: u64, whole: bool, pos: u64, /** Where the kernel believes it is. */ told: u64, cloexec: bool, until: f64 }

/// How often a program may hold signals back without a question to the kernel, at whose answer waiting ones are handled.
const HELD_MAX: u32 = 256;
/// What the kernel knows of the program's signals: those with a handler, those ignored, and those held back. `held` is what it does not know yet.
struct Masks { told: (u64, u64, u64), held: Option<u64>, times: u32, /** What is held back had come when the kernel answered last. */ waits: bool }

struct Seen { found: usi::Result<usi::Stat>, since: Changes, at: f64 }

#[derive(Default)]
pub struct Ahead {
    seen: HashMap<At, Seen>,
    /// The folders' descriptors in there, and whether one of them has become something else.
    dirs: Vec<Fd>, moved: bool,
    /// What the kernel said last of changes, and when.
    last: (Changes, f64),
    near: Option<Near>,
    /// The last small read that went to the kernel, and how many events there were before it.
    run: Option<(Fd, u64)>,
    /// What the kernel has yet to be told, in this order.
    untold: Vec<Req>,
    masks: Option<Masks>,
    /// Descriptors that are surely open, and whether there are no others.
    open: (BTreeSet<Fd>, bool),
    /// Whether these stay behind when another program takes this one's place.
    stays: HashMap<Fd, bool>,
    /// The mask for the modes of new files, once it is known. Only the program itself changes it.
    umask: Option<u16>,
    /// The kernel should hear what is untold now.
    urgent: bool,
    /// How often something went to the kernel or came from it.
    events: u64,
    /// Other threads that share this memory tell each other what they do without asking the kernel.
    pub off: bool,
    /// The descriptor on which a program writes many small pieces that may arrive together (`URE_GATHER`).
    pub gathers: Option<Fd>,
    /// The files that such a program has begun to write. The same goes for them.
    begun: BTreeSet<Fd>,
}

impl Ahead {
    /// The answer, if it is known here.
    pub fn answer(&mut self, req: &Req, now: f64) -> Option<Reply> {
        match req {
            Req::Stat { at } | Req::LinkStat { at } => return Some(self.saw(at, now)?.clone().map(Val::Stat)),
            Req::LinkRead { at } => return Some(Err(self.saw(at, now)?.clone().err().unwrap_or_else(|| Error::new(Code::EINVAL, &at.path)))),
            Req::Open { at, flags } | Req::LinkOpen { at, flags } if !flags.create => return self.saw(at, now)?.clone().err().map(Err),
            Req::Chdir { .. } => { self.seen.clear(); self.dirs.clear(); self.moved = true; }
            Req::Renumber { from, to } => { self.no_folder(*from); self.no_folder(*to); }
            Req::Close { fd: to } | Req::Dup { to: Some(to), .. } => self.no_folder(*to),
            Req::FdInfo { fd } if self.open.1 && !self.open.0.contains(fd) => return Some(Err(Code::EBADF.into())),
            Req::Signals { set: Some(set) } => return self.holds(*set).map(Ok),
            _ => {}
        }
        if let Some(v) = self.near_answer(req, now) { if let Req::Close { fd } = req { self.open.0.remove(fd); } return Some(Ok(v)); }
        self.known_open(req).map(Ok)
    }
    /// This descriptor will be something else, or nothing.
    fn no_folder(&mut self, fd: Fd) {
        self.stays.remove(&fd); self.begun.remove(&fd);
        if self.dirs.contains(&fd) { self.dirs.retain(|d| *d != fd); self.seen.retain(|at, _| at.dir != Some(fd)); self.moved = true; }
    }
    /// Whether the answer to this names descriptors that are open from then on.
    pub fn opens(req: &Req) -> bool { matches!(req, Req::Pipe | Req::Open { .. } | Req::LinkOpen { .. } | Req::Dup { .. } | Req::DupAbove { .. } | Req::CloseOnExec { .. } | Req::Umask { .. }) }
    pub fn is_open(&mut self, req: &Req, val: &Val) {
        let mut opened = |fd, stays: Option<bool>| { self.open.0.insert(fd); match stays { Some(s) => self.stays.insert(fd, s), None => self.stays.remove(&fd) }; };
        if let (Req::Open { flags, .. } | Req::LinkOpen { flags, .. }, Val::Num(fd)) = (req, val) && self.gathers.is_some() && !self.off && flags.create && flags.truncate { self.begun.insert(*fd as Fd); }
        match (req, val) {
            (Req::Umask { to }, Val::Num(was)) => self.umask = Some(to.map_or(*was as u16, |m| m & 0o777)),
            (_, Val::Fds(a, b)) => for fd in [*a, *b] { opened(fd, Some(false)); },
            (Req::CloseOnExec { fd, .. }, Val::Num(n)) => opened(*fd, Some(*n != 0)),
            (Req::DupAbove { cloexec, .. }, Val::Num(fd)) => opened(*fd as Fd, Some(*cloexec)),
            (Req::Dup { fd, to }, Val::Num(new)) => if *to != Some(*fd) { opened(*new as Fd, Some(false)) },
            (_, Val::Num(fd)) => opened(*fd as Fd, None),
            _ => {}
        }
    }
    /// For a child that begins in this memory (`linux::borrow`) when the kernel knows everything: it has what this process has, but no
    /// signals wait for it.
    pub fn child(&mut self) -> Ahead {
        Ahead {
            seen: std::mem::take(&mut self.seen), dirs: self.dirs.clone(), last: self.last, open: (self.open.0.clone(), false), stays: self.stays.clone(), umask: self.umask, off: self.off,
            masks: self.masks.as_ref().map(|m| Masks { told: m.told, held: None, times: 0, waits: false }), ..Ahead::default()
        }
    }
    /// The child is gone. What it saw holds for this process too, unless its folders were others. `waits` as for `came`.
    pub fn child_left(&mut self, child: Ahead, waits: bool) {
        if child.moved || child.dirs != self.dirs { self.dirs.clear(); } else { self.seen = child.seen; }
        self.came(child.last.0, waits, child.last.1);
    }
    /// What the program itself decides. Nothing can go wrong with these where the descriptor is open, but others may wait for a pipe to be closed.
    fn known_open(&mut self, req: &Req) -> Option<Val> {
        if self.off { return None; }
        let open = &mut self.open.0;
        let r = match req {
            Req::Close { fd } => open.remove(fd).then_some(Val::Unit),
            Req::Dup { fd, to: Some(to) } if open.contains(fd) && (*to <= 2 || open.contains(to)) => { open.insert(*to); Some(Val::Num(*to as u64)) }
            Req::Umask { to: None } => return self.umask.map(|m| Val::Num(m as u64)),
            Req::Umask { to: Some(to) } => self.umask.map(|was| { self.umask = Some(to & 0o777); Val::Num(was as u64) }),
            Req::CloseOnExec { fd, to: None } if open.contains(fd) => return self.stays.get(fd).map(|s| Val::Num(*s as u64)),
            Req::CloseOnExec { fd, to: Some(to) } if open.contains(fd) => { self.stays.insert(*fd, *to); Some(Val::Num(*to as u64)) }
            // It is another file then, or none.
            Req::Renumber { from, .. } => { open.remove(from); None }
            _ => None,
        }?;
        self.untold.push(req.clone());
        self.urgent = true;
        Some(r)
    }
    /// A signal for which the program has a handler, or which it ignores, waits in the kernel until the program's next request anyway. So the
    /// kernel need not know before that request that it is held back, and never if that is over by then. All else it hears at once: a signal
    /// without a handler acts by itself, and one that it already holds back may be due.
    fn holds(&mut self, (handled, ignored, blocked): (u64, u64, u64)) -> Option<Val> {
        if let Some(m) = &mut self.masks && !self.off && (handled, ignored) == (m.told.0, m.told.1) && m.told.2 & !blocked == 0 && blocked & !m.told.2 & !(handled | ignored) == 0 && m.times < HELD_MAX {
            m.times += 1;
            m.held = (blocked != m.told.2).then_some(blocked);
            return Some(Val::Num(ignored));
        }
        // What was held back may be waiting, and is due before the program goes on. Nobody waits for all the rest.
        if let Some(m) = &mut self.masks && !self.off && (!m.waits || m.told.2 & !blocked == 0) && m.times < HELD_MAX {
            m.times += 1;
            (m.told, m.held) = ((handled, ignored, blocked), None);
            self.untold.push(Req::Signals { set: Some(m.told) });
            self.urgent = true;
            return Some(Val::Num(ignored & !handled));
        }
        self.masks = Some(Masks { told: (handled, ignored, blocked), held: None, times: 0, waits: true });
        None
    }
    /// A process begins, and its kernel sent this along.
    pub fn begin(&mut self, begin: &usi::Begin, now: f64) {
        self.masks = Some(Masks { told: begin.signals, held: None, times: 0, waits: begin.waits });
        if !self.off { self.open = (begin.fds.iter().copied().collect(), true); }
        if let Some((at, stat, since)) = &begin.cwd && !self.off { self.last = (*since, now); self.dirs.extend(at.dir); self.seen.insert(at.clone(), Seen { found: Ok(*stat), since: *since, at: now }); }
    }
    /// What the kernel should hear now, although the program has its answer already.
    pub fn tells(&mut self) -> Option<Req> { std::mem::take(&mut self.urgent).then(|| Req::Told { what: self.leaves() }) }
    /// What is known to be there, and still so when the kernel answered last.
    fn saw(&self, at: &At, now: f64) -> Option<&usi::Result<usi::Stat>> {
        let s = self.seen.get(at)?;
        let holds = match &s.found { Ok(f) if f.kind == usi::NodeKind::File => s.since == self.last.0, _ => s.since.names == self.last.0.names };
        (holds && now < self.last.1 + BELIEVED_MS && now < s.at + SEEN_MS).then_some(&s.found)
    }
    fn near_answer(&mut self, req: &Req, now: f64) -> Option<Val> {
        if let Req::Write { fd, data, at: None } = req && (self.gathers == Some(*fd) || self.begun.contains(fd)) {
            self.settle();
            let had = match self.untold.last_mut() { Some(Req::Write { fd: f, data: d, .. }) if f == fd => { d.extend(data); d.len() } _ => { self.untold.push(req.clone()); data.len() } };
            // The last piece goes by itself, and takes the others along.
            if had > GATHERED_MAX && let Some(Req::Write { data: d, .. }) = self.untold.last_mut() { d.truncate(had - data.len()); return None; }
            return Some(Val::Num(data.len() as u64));
        }
        if matches!(req, Req::Lock { .. }) { self.off = true; }
        let n = self.near.as_mut().filter(|n| now < n.until)?;
        match req {
            Req::Close { fd } if *fd == n.fd => { self.near = None; self.untold.push(req.clone()); Some(Val::Unit) }
            Req::CloseOnExec { fd, to } if *fd == n.fd => { n.cloexec = to.unwrap_or(n.cloexec); Some(Val::Num(n.cloexec as u64)) }
            Req::FdInfo { fd } if *fd == n.fd => n.info.clone().map(Val::FdInfo),
            Req::Read { fd, len, at } if *fd == n.fd => {
                let d = n.data.as_ref()?;
                let (from, len) = (at.unwrap_or(n.pos).checked_sub(n.from)?.min(d.len() as u64) as usize, (*len as usize).min(usi::MAX_IO));
                // Programs take less than they asked for as a file's end.
                if !n.whole && from + len > d.len() { return None; }
                let part = d[from..(from + len).min(d.len())].to_vec();
                if at.is_none() { n.pos += part.len() as u64; }
                Some(Val::Data(part))
            }
            Req::Seek { fd, offset, whence } if *fd == n.fd => {
                let base = match whence { Whence::Set => 0, Whence::Cur => n.pos, Whence::End => n.info.as_ref()?.size };
                n.pos = base.checked_add_signed(*offset).filter(|p| *p <= i64::MAX as u64)?;
                Some(Val::Num(n.pos))
            }
            _ => None,
        }
    }
    /// What to ask instead of this, so that the next answers come along, and what `opened` needs to know.
    pub fn instead(&mut self, req: &Req) -> Option<(Req, u64)> {
        if self.off { return None; }
        if let Req::Read { fd, len, at: None } = *req && (1..=PIECE_MAX).contains(&len) {
            // The one before was the last that anybody heard of the kernel.
            let runs = self.run.is_some_and(|(f, asked)| f == fd && self.events == asked + 2);
            self.run = Some((fd, self.events));
            return runs.then(|| (Req::ReadOn { fd, len, more: (RUN / len - 1) * len }, self.events));
        }
        match req { Req::Stat { at } => return Some((Req::Look { at: at.clone(), follow: true }, self.events)), Req::LinkStat { at } => return Some((Req::Look { at: at.clone(), follow: false }, self.events)), _ => {} }
        let (at, flags, follow) = match req { Req::Open { at, flags } => (at, flags, true), Req::LinkOpen { at, flags } => (at, flags, false), _ => return None };
        let OpenFlags { read: true, write: false, create: false, truncate: false, directory: false, .. } = flags else { return None };
        Some((Req::OpenAhead { at: at.clone(), flags: *flags, follow }, self.events))
    }
    /// The answer to that, as the program expects it. It counts only if nothing else went or came meanwhile.
    pub fn opened(&mut self, reply: Reply, asked: u64, now: f64) -> Reply {
        let Val::Opened { fd, info, data } = reply? else { return Err(usi::Code::EIO.into()) };
        self.open.0.insert(fd);
        if let Some(info) = info && self.events == asked + 2 && !self.off { self.near = Some(Near { fd, info: Some(info), data, from: 0, whole: true, pos: 0, told: 0, cloexec: false, until: now + BELIEVED_MS }); }
        Ok(Val::Num(fd as u64))
    }
    /// The answer to `ReadOn`, as the program expects it.
    pub fn ran(&mut self, req: &Req, reply: Reply, asked: u64, now: f64) -> Reply {
        let (Req::ReadOn { fd, len, more }, reply) = (req, reply?) else { return Err(Code::EIO.into()) };
        let Val::Ran { mut data, at } = reply else { return Ok(reply) };
        let whole = data.len() < (*len + *more) as usize;
        let rest = data.split_off(data.len().min(*len as usize));
        if self.events == asked + 2 && !self.off { self.near = Some(Near { fd: *fd, info: None, data: Some(rest), from: at, whole, pos: at, told: at, cloexec: false, until: now + BELIEVED_MS }); }
        Ok(Val::Data(data))
    }
    /// The answer to `Look`, as the program expects it.
    pub fn looked(&mut self, at: At, reply: Reply, now: f64) -> Reply {
        let Val::Looked { found, since } = reply? else { return Err(Code::EIO.into()) };
        if let Some(since) = since {
            if self.seen.len() >= SEEN_MAX { self.seen.clear(); self.dirs.clear(); }
            if let Some(d) = at.dir && !self.dirs.contains(&d) { self.dirs.push(d); }
            self.seen.insert(at, Seen { found: found.clone(), since, at: now });
        }
        found.map(Val::Stat)
    }
    fn settle(&mut self) {
        let Some(n) = self.near.take() else { return };
        if n.cloexec { self.untold.push(Req::CloseOnExec { fd: n.fd, to: Some(true) }); }
        if n.pos != n.told { self.untold.push(Req::Seek { fd: n.fd, offset: n.pos as i64, whence: Whence::Set }); }
    }
    /// A request goes to the kernel: what it has to be told first.
    pub fn leaves(&mut self) -> Vec<Req> {
        self.settle();
        self.events += 1;
        if let Some(m) = &mut self.masks && let Some(b) = m.held.take() { m.told.2 = b; self.untold.push(Req::Signals { set: Some(m.told) }); }
        std::mem::take(&mut self.untold)
    }
    /// An answer came, to whichever thread.
    pub fn came(&mut self, last: Changes, waits: bool, now: f64) { self.settle(); self.events += 1; self.last = (last, now); self.open.1 = false; if let Some(m) = &mut self.masks { (m.times, m.waits) = (0, waits); } }
    /// The program ends. Only what it wrote still matters.
    pub fn ends(&mut self) -> Vec<Req> { self.near = None; self.untold.drain(..).filter(|r| matches!(r, Req::Write { .. })).collect() }
}
const _: () = assert!(AHEAD_MAX <= usi::MAX_IO as u64);

#[cfg(test)]
mod tests {
    use super::*;
    use usi::{FdFlags, FdKind, NodeKind};

    const READ: OpenFlags = OpenFlags { asks: false, read: true, write: false, append: false, nonblock: false, create: false, exclusive: false, truncate: false, directory: false, rights: (0, 0), mode: None };
    fn info(size: u64) -> FdInfo { FdInfo { kind: FdKind::File, size, mtime_ms: 5.0, atime_ms: 5.0, ino: 9, flags: FdFlags { read: true, ..FdFlags::default() }, rights: (0, 0), preopen: None, mode: None, links: 1 } }
    fn open(a: &mut Ahead, data: Option<&[u8]>) {
        let asked = a.events; a.leaves(); a.came(A, false, 0.0);
        let size = data.map_or(1 << 20, |d| d.len() as u64);
        assert_eq!(a.opened(Ok(Val::Opened { fd: 7, info: Some(info(size)), data: data.map(<[u8]>::to_vec) }), asked, 0.0), Ok(Val::Num(7)));
    }
    fn read(len: u32) -> Req { Req::Read { fd: 7, len, at: None } }
    fn data(b: &[u8]) -> Option<Reply> { Some(Ok(Val::Data(b.to_vec()))) }

    /// Bash holds SIGCHLD back twice in every turn of a loop.
    #[test] fn a_signal_held_back_for_a_moment_is_nobodys_business() {
        const CHLD: u64 = 1 << 16; const TERM: u64 = 1 << 14; const PIPE: u64 = 1 << 12;
        let set = |b| Req::Signals { set: Some((CHLD, PIPE, b)) };
        // Goes to the kernel as the runtime sends it, and says what the kernel hears first.
        let goes = |a: &mut Ahead, r: &Req| { assert_eq!(a.answer(r, 0.0), None, "{r:?}"); let l = a.leaves(); a.came(A, true, 0.0); l };
        let mut a = Ahead::default(); goes(&mut a, &set(0));
        for _ in 0..3 { assert_eq!(a.answer(&set(CHLD), 0.0), Some(Ok(Val::Num(PIPE)))); assert_eq!(a.answer(&set(0), 0.0), Some(Ok(Val::Num(PIPE)))); }
        assert_eq!(a.leaves(), [], "it is as it was"); a.came(A, false, 0.0);
        assert!(a.answer(&set(CHLD | PIPE), 0.0).is_some()); assert_eq!(a.leaves(), [set(CHLD | PIPE)], "before the next question"); a.came(A, true, 0.0); assert_eq!(a.leaves(), []);
        goes(&mut a, &set(CHLD)); a.came(A, true, 0.0); assert_eq!(goes(&mut a, &set(0)), [], "what the kernel holds back may be waiting");
        assert!(a.answer(&set(CHLD), 0.0).is_some()); assert!(a.answer(&Req::Signals { set: Some((CHLD | TERM, PIPE, CHLD)) }, 0.0).is_some()); assert_eq!(a.tells(), Some(Req::Told { what: vec![Req::Signals { set: Some((CHLD | TERM, PIPE, CHLD)) }] }), "handlers go at once, with all the rest"); a.came(A, true, 0.0);
        // A program that does nothing else hears of its signals now and then.
        goes(&mut a, &set(0)); let quiet = (0..2000).take_while(|i| a.answer(&set(if i % 2 == 0 { CHLD } else { 0 }), 0.0).is_some()).count(); assert!((100..1000).contains(&quiet), "{quiet}");
        let mut a = Ahead { off: true, ..Ahead::default() }; goes(&mut a, &set(0)); goes(&mut a, &set(CHLD));
    }
    /// Bash's children set their signals three times before they give way to a program.
    #[test] fn nobody_waits_for_signals_to_be_set() {
        const CHLD: u64 = 1 << 16; const INT: u64 = 1 << 1; const TERM: u64 = 1 << 14;
        let set = |h, i, b| Req::Signals { set: Some((h, i, b)) }; let told = |h, i, b| Some(Req::Told { what: vec![set(h, i, b)] }); let ok = |i| Some(Ok(Val::Num(i)));
        let begin = usi::Begin { signals: (CHLD, TERM, CHLD | INT), ..usi::Begin::default() };
        let mut a = Ahead::default(); a.begin(&begin, 0.0);
        assert_eq!(a.answer(&set(CHLD, TERM, 0), 0.0), ok(TERM), "nothing waits for a child yet"); assert_eq!(a.tells(), told(CHLD, TERM, 0)); assert_eq!(a.tells(), None);
        assert_eq!(a.answer(&set(0, 0, 0), 0.0), ok(0)); assert_eq!(a.tells(), told(0, 0, 0)); assert_eq!(a.leaves(), [], "once is enough");
        // Without a handler this one would end the program, whatever that does meanwhile.
        a.came(A, false, 0.0); assert_eq!(a.answer(&set(0, 0, INT), 0.0), ok(0)); assert_eq!(a.tells(), told(0, 0, INT));
        a.leaves(); a.came(A, true, 0.0); assert_eq!(a.answer(&set(0, 0, 0), 0.0), None, "it has come, and is due before the program goes on"); a.leaves(); a.came(A, false, 0.0);
        // What the program has yet to say otherwise goes first.
        a.answer(&set(CHLD, 0, 0), 0.0); a.tells(); a.untold.push(Req::Close { fd: 9 }); a.answer(&set(0, 0, 0), 0.0); assert_eq!(a.tells(), Some(Req::Told { what: vec![Req::Close { fd: 9 }, set(0, 0, 0)] }));
        // One that has come is due before the program goes on.
        let mut a = Ahead::default(); a.begin(&usi::Begin { waits: true, ..begin }, 0.0); assert_eq!(a.answer(&set(CHLD, TERM, 0), 0.0), None);
        // Who does nothing else hears of its signals now and then.
        a.leaves(); a.came(A, false, 0.0); let quiet = (0..2000).take_while(|i| { let r = a.answer(&set(if i % 2 == 0 { INT } else { 0 }, 0, 0), 0.0); a.tells(); r.is_some() }).count(); assert!((100..1000).contains(&quiet), "{quiet}");
    }
    /// The C library looks for folders among a program's descriptors, and whether the working directory is there.
    #[test] fn a_program_begins_without_questions() {
        let cwd = At { dir: Some(usi::PREOPENS), path: "home/user".into() }; let begin = usi::Begin { fds: vec![0, 1, 2, 5], cwd: Some((cwd.clone(), stat(NodeKind::Dir), A)), ..usi::Begin::default() };
        let mut a = Ahead::default(); a.begin(&begin, 100.0);
        assert_eq!(a.answer(&Req::FdInfo { fd: 3 }, 101.0), Some(Err(Code::EBADF.into()))); assert_eq!(a.answer(&Req::FdInfo { fd: 5 }, 101.0), None);
        assert_eq!(a.answer(&Req::Stat { at: cwd.clone() }, 101.0), Some(Ok(Val::Stat(stat(NodeKind::Dir))))); assert_eq!(a.answer(&Req::Stat { at: cwd }, 200.0), None, "after a while");
        a.leaves(); a.came(A, false, 101.0); assert_eq!(a.answer(&Req::FdInfo { fd: 3 }, 101.0), None, "it may have opened something");
    }
    /// The parts of a pipeline put their ends of the pipes in place, and close the others.
    #[test] fn nobody_waits_for_descriptors_to_be_put_in_place() {
        let begin = usi::Begin { fds: vec![0, 1, 2, 5, 6, 255], ..usi::Begin::default() }; let mut a = Ahead::default(); a.begin(&begin, 0.0);
        let told = |r: &Req| Some(Req::Told { what: vec![r.clone()] }); let close = |fd| Req::Close { fd }; let dup = |fd, to| Req::Dup { fd, to: Some(to) };
        for (r, v) in [(close(255), Val::Unit), (dup(5, 0), Val::Num(0)), (close(5), Val::Unit)] { assert_eq!(a.answer(&r, 0.0), Some(Ok(v))); assert_eq!(a.tells(), told(&r)); }
        for r in [close(5), dup(5, 1), dup(6, 9)] { assert_eq!(a.answer(&r, 0.0), None, "the kernel says what is wrong: {r:?}"); }
        a.leaves(); a.came(A, false, 0.0); assert_eq!(a.answer(&close(6), 0.0), Some(Ok(Val::Unit)), "it is still open"); a.tells();
        a.answer(&Req::Renumber { from: 2, to: 1 }, 0.0); assert_eq!(a.answer(&close(2), 0.0), None);
        let mut a = Ahead { off: true, ..Ahead::default() }; a.begin(&begin, 0.0); assert_eq!(a.answer(&close(255), 0.0), None);
    }
    #[test] fn what_was_opened_is_open_until_it_is_closed() {
        let mut a = Ahead::default(); let close = |fd| Req::Close { fd }; let look = |a: &mut Ahead, fd| { let p = At { dir: Some(fd), path: "x".into() }; a.looked(p.clone(), Ok(Val::Looked { found: file(), since: Some(A) }), 0.0).unwrap(); Req::Stat { at: p } };
        assert!(Ahead::opens(&Req::Pipe)); a.leaves(); a.came(A, false, 0.0); a.is_open(&Req::Pipe, &Val::Fds(3, 4));
        assert_eq!(a.answer(&close(3), 0.0), Some(Ok(Val::Unit))); a.tells(); assert_eq!(a.answer(&close(3), 0.0), None);
        // The file that the program is busy with is closed elsewhere.
        let asked = a.events; a.leaves(); a.came(A, false, 0.0); a.opened(Ok(Val::Opened { fd: 7, info: Some(info(5)), data: None }), asked, 0.0).unwrap();
        assert_eq!(a.answer(&close(7), 0.0), Some(Ok(Val::Unit))); assert_eq!(a.answer(&close(7), 0.0), None, "only once");
        // Lookups below other folders stay.
        a.leaves(); a.came(A, false, 0.0); let (root, five) = (look(&mut a, 1000), look(&mut a, 5));
        a.answer(&Req::Dup { fd: 4, to: Some(1) }, 0.0); a.tells(); a.came(A, false, 0.0); assert!(a.answer(&root, 0.0).is_some() && a.answer(&five, 0.0).is_some());
        a.answer(&Req::Dup { fd: 4, to: Some(5) }, 0.0); a.leaves(); a.came(A, false, 0.0); assert!(a.answer(&root, 0.0).is_some()); assert_eq!(a.answer(&five, 0.0), None);
    }
    /// Bash learns its mask by setting another one and then the old one again, for each program that it starts.
    #[test] fn the_mask_for_new_files_is_asked_for_once() {
        let set = |to| Req::Umask { to }; let is = |n| Some(Ok(Val::Num(n)));
        let mut a = Ahead::default(); a.begin(&usi::Begin { fds: vec![0, 1, 2], ..usi::Begin::default() }, 0.0);
        assert_eq!(a.answer(&set(Some(0)), 0.0), None); assert!(Ahead::opens(&set(None))); a.is_open(&set(Some(0)), &Val::Num(0o22));
        assert_eq!(a.answer(&set(Some(0o1022)), 0.0), is(0), "what it was before"); assert_eq!(a.tells(), Some(Req::Told { what: vec![set(Some(0o1022))] }));
        assert_eq!(a.answer(&set(None), 0.0), is(0o22)); assert_eq!(a.tells(), None, "a question changes nothing");
        assert_eq!(a.child().answer(&set(None), 0.0), is(0o22)); let mut c = a.child(); c.answer(&set(Some(0o77)), 0.0); a.child_left(c, false); assert_eq!(a.answer(&set(None), 0.0), is(0o22), "a child has its own");
        let mut b = Ahead::default(); b.is_open(&set(None), &Val::Num(0o27)); assert_eq!(b.answer(&set(None), 0.0), is(0o27)); assert!(!b.open.0.contains(&0o27), "it is no descriptor");
        b.off = true; assert_eq!(b.answer(&set(None), 0.0), None, "another thread may have set it");
    }
    /// Bash asks this of each descriptor that it saves, several times.
    #[test] fn whether_a_descriptor_stays_behind_is_known() {
        let ask = |fd| Req::CloseOnExec { fd, to: None }; let set = |fd, to| Req::CloseOnExec { fd, to: Some(to) }; let is = |b: bool| Some(Ok(Val::Num(b as u64)));
        let mut a = Ahead::default(); a.begin(&usi::Begin { fds: vec![0, 1, 2], ..usi::Begin::default() }, 0.0);
        assert_eq!(a.answer(&ask(1), 0.0), None); a.is_open(&ask(1), &Val::Num(0)); assert_eq!(a.answer(&ask(1), 0.0), is(false));
        a.is_open(&Req::DupAbove { fd: 1, least: 10, cloexec: true }, &Val::Num(10)); assert_eq!(a.answer(&ask(10), 0.0), is(true));
        assert_eq!(a.answer(&set(10, false), 0.0), is(false)); assert_eq!(a.tells(), Some(Req::Told { what: vec![set(10, false)] })); assert_eq!(a.answer(&ask(10), 0.0), is(false));
        a.answer(&set(10, true), 0.0); a.tells(); a.answer(&Req::Dup { fd: 1, to: Some(10) }, 0.0); assert_eq!(a.answer(&ask(10), 0.0), None, "it is another one now"); a.tells();
        a.answer(&Req::Close { fd: 10 }, 0.0); assert_eq!(a.answer(&ask(10), 0.0), None); assert_eq!(a.answer(&set(10, true), 0.0), None, "the kernel says that it is closed");
    }
    /// Bash's children that only start a program run in Bash's memory.
    #[test] fn a_child_in_this_memory_has_its_own_state() {
        let begin = usi::Begin { fds: vec![0, 1, 2, 255], signals: (0, 1, 2), ..usi::Begin::default() }; let mut a = Ahead::default(); a.begin(&begin, 0.0); a.leaves(); a.came(A, true, 0.0);
        let at = |d, p: &str| At { dir: Some(d), path: p.into() }; let saw = || Ok(Val::Looked { found: file(), since: Some(A) }); a.looked(at(1000, "bin"), saw(), 0.0).unwrap();
        let mut c = a.child(); assert!(c.answer(&Req::Stat { at: at(1000, "bin") }, 0.0).is_some());
        assert_eq!(c.answer(&Req::Close { fd: 255 }, 0.0), Some(Ok(Val::Unit))); assert_eq!(c.answer(&Req::Signals { set: Some((0, 0, 0)) }, 0.0), Some(Ok(Val::Num(0))), "nothing waits for it");
        assert_eq!(c.tells(), Some(Req::Told { what: vec![Req::Close { fd: 255 }, Req::Signals { set: Some((0, 0, 0)) }] })); c.looked(at(1000, "etc"), saw(), 1.0).unwrap();
        a.child_left(c, true);
        assert!(a.answer(&Req::Stat { at: at(1000, "bin") }, 1.0).is_some() && a.answer(&Req::Stat { at: at(1000, "etc") }, 1.0).is_some(), "what it saw");
        assert_eq!(a.answer(&Req::Close { fd: 255 }, 1.0), Some(Ok(Val::Unit)), "this one is open still"); a.leaves(); a.came(A, true, 1.0);
        assert_eq!(a.answer(&Req::Signals { set: Some((0, 1, 0)) }, 1.0), None, "one that is held back has come");
        let mut c = a.child(); c.looked(at(9, "x"), saw(), 1.0).unwrap(); a.child_left(c, false); assert_eq!(a.answer(&Req::Stat { at: at(9, "x") }, 1.0), None, "a folder of the child's own");
    }
    #[test] fn only_plain_reading_is_opened_ahead() {
        let mut a = Ahead::default(); let mut o = |flags| a.instead(&Req::Open { at: "f".into(), flags }).map(|r| r.0);
        assert_eq!(o(READ), Some(Req::OpenAhead { at: "f".into(), flags: READ, follow: true }));
        for f in [OpenFlags { write: true, ..READ }, OpenFlags { create: true, ..READ }, OpenFlags { truncate: true, ..READ }, OpenFlags { directory: true, ..READ }] { assert_eq!(o(f), None); }
        assert_eq!(a.instead(&Req::LinkOpen { at: "f".into(), flags: READ }).map(|r| r.0), Some(Req::OpenAhead { at: "f".into(), flags: READ, follow: false }));
    }
    #[test] fn a_file_is_looked_at_read_and_closed_without_a_question() {
        let mut a = Ahead::default(); open(&mut a, Some(b"hello"));
        assert_eq!(a.answer(&Req::CloseOnExec { fd: 7, to: Some(true) }, 1.0), Some(Ok(Val::Num(1))));
        assert_eq!(a.answer(&Req::FdInfo { fd: 7 }, 1.0), Some(Ok(Val::FdInfo(info(5)))));
        assert_eq!(a.answer(&read(3), 1.0), data(b"hel")); assert_eq!(a.answer(&read(9), 1.0), data(b"lo")); assert_eq!(a.answer(&read(9), 1.0), data(b""));
        assert_eq!(a.answer(&Req::Read { fd: 7, len: 2, at: Some(1) }, 1.0), data(b"el"));
        assert_eq!(a.answer(&Req::Seek { fd: 7, offset: -1, whence: Whence::End }, 1.0), Some(Ok(Val::Num(4)))); assert_eq!(a.answer(&read(9), 1.0), data(b"o"));
        assert_eq!(a.answer(&Req::Close { fd: 7 }, 1.0), Some(Ok(Val::Unit))); assert_eq!(a.answer(&read(9), 1.0), None);
        assert_eq!(a.leaves(), [Req::Close { fd: 7 }]); assert_eq!(a.leaves(), []);
    }
    #[test] fn the_kernel_learns_the_position_before_anything_else() {
        let mut a = Ahead::default(); open(&mut a, Some(b"hello")); a.answer(&Req::CloseOnExec { fd: 7, to: Some(true) }, 1.0); a.answer(&read(3), 1.0);
        assert_eq!(a.leaves(), [Req::CloseOnExec { fd: 7, to: Some(true) }, Req::Seek { fd: 7, offset: 3, whence: Whence::Set }]);
        assert_eq!(a.answer(&read(3), 1.0), None);
    }
    #[test] fn what_may_have_changed_is_asked_again() {
        let mut a = Ahead::default(); open(&mut a, Some(b"hello")); assert_eq!(a.answer(&read(3), 60.0), None, "after a while");
        open(&mut a, Some(b"hello")); a.came(A, false, 0.0); assert_eq!(a.answer(&read(3), 1.0), None, "another thread heard something");
        let asked = a.events; a.leaves(); a.leaves(); a.came(A, false, 0.0);
        a.opened(Ok(Val::Opened { fd: 7, info: Some(info(1)), data: Some(vec![1]) }), asked, 0.0).unwrap(); assert_eq!(a.answer(&read(3), 1.0), None, "another thread asked meanwhile");
        let (o, one) = (Req::Open { at: "f".into(), flags: READ }, |fd| Ok(Val::Opened { fd, info: Some(info(1)), data: Some(vec![1]) }));
        let asked = a.instead(&o).unwrap().1; a.leaves(); a.instead(&o); a.leaves(); a.came(A, false, 0.0); a.opened(one(7), asked, 0.0).unwrap(); assert_eq!(a.answer(&read(3), 1.0), None, "two threads open files at once");
        open(&mut a, None); assert_eq!(a.answer(&Req::FdInfo { fd: 7 }, 1.0), Some(Ok(Val::FdInfo(info(1 << 20))))); assert_eq!(a.answer(&read(3), 1.0), None, "a large file");
        assert_eq!(a.answer(&Req::Seek { fd: 7, offset: -1, whence: Whence::Set }, 1.0), None, "the kernel says what is wrong");
        assert_eq!(a.answer(&Req::Close { fd: 8 }, 1.0), None);
    }
    /// Reads a piece as the runtime does, from a kernel whose file is `f`; says whether the kernel was asked, and what it was told first.
    fn piece(a: &mut Ahead, f: &[u8], pos: &mut u64, len: u32, now: f64) -> (Vec<u8>, Option<Vec<Req>>) {
        let req = read(len);
        if let Some(r) = a.answer(&req, now) { return (r.unwrap().data().unwrap(), None); }
        let instead = a.instead(&req); let told = a.leaves();
        for t in &told { if let Req::Seek { offset, whence: Whence::Set, .. } = t { *pos = *offset as u64; } }
        let part = |n: u32| f[(*pos as usize).min(f.len())..(*pos as usize + n as usize).min(f.len())].to_vec();
        a.came(A, false, now);
        let Some((on, asked)) = instead else { let d = part(len); *pos += d.len() as u64; return (d, Some(told)); };
        let Req::ReadOn { len, more, .. } = on else { panic!("{on:?}") };
        let data = part(len + more); *pos += (len as u64).min(data.len() as u64); let at = *pos;
        (a.ran(&on, Ok(Val::Ran { data, at }), asked, now).unwrap().data().unwrap(), Some(told))
    }
    #[test] fn a_file_read_from_front_to_back_comes_in_large_pieces() {
        let f: Vec<u8> = (0..1_000_000u32).map(|i| (i / 7) as u8).collect(); let (mut a, mut pos, mut all, mut asked) = (Ahead::default(), 0, vec![], 0);
        loop { let (d, k) = piece(&mut a, &f, &mut pos, 8192, 0.0); asked += k.is_some() as u32; if d.is_empty() { break; } assert!(d.len() == 8192 || all.len() + d.len() == f.len(), "no short piece before the end"); all.extend(d); }
        assert!(all == f); assert_eq!(asked, 5, "one piece, and then four times a quarter of a megabyte, the last with the end");
    }
    #[test] fn reading_on_never_hides_anything() {
        let f = vec![7; 900_000]; let new = || { let (mut a, mut pos) = (Ahead::default(), 0); for _ in 0..3 { piece(&mut a, &f, &mut pos, 100, 0.0); } (a, pos) };
        // What was read here is told before anything else, and then nothing is known any more.
        let (mut a, _) = new(); assert_eq!(a.leaves(), [Req::Seek { fd: 7, offset: 300, whence: Whence::Set }]); a.came(A, false, 0.0); assert_eq!(a.answer(&read(100), 0.0), None);
        let (mut a, _) = new(); assert_eq!(a.answer(&read(100), 60.0), None, "after a while"); assert_eq!(a.answer(&Req::FdInfo { fd: 7 }, 0.0), None); assert_eq!(a.answer(&Req::Read { fd: 8, len: 100, at: None }, 0.0), None);
        assert_eq!(a.answer(&Req::Seek { fd: 7, offset: 0, whence: Whence::Cur }, 0.0), Some(Ok(Val::Num(300)))); assert_eq!(a.answer(&Req::Seek { fd: 7, offset: 0, whence: Whence::End }, 0.0), None);
        // Back to what is not here any more, and beyond it.
        a.answer(&Req::Seek { fd: 7, offset: 10, whence: Whence::Set }, 0.0); assert_eq!(a.answer(&read(5), 0.0), None); a.answer(&Req::Seek { fd: 7, offset: 800_000, whence: Whence::Set }, 0.0); assert_eq!(a.answer(&read(5), 0.0), None);
        assert_eq!(a.leaves(), [Req::Seek { fd: 7, offset: 800_000, whence: Whence::Set }]);
        // Whoever does something else in between is not helped, nor who reads large pieces.
        let mut a = Ahead::default(); for _ in 0..3 { assert_eq!(a.instead(&read(100)), None); a.leaves(); a.came(A, false, 0.0); a.leaves(); a.came(A, false, 0.0); }
        let mut a = Ahead::default(); for _ in 0..3 { assert_eq!(a.instead(&read(1 << 20)), None); a.leaves(); a.came(A, false, 0.0); }
        // From a pipe only what was asked for came.
        let on = Req::ReadOn { fd: 7, len: 100, more: 100 }; assert_eq!(a.ran(&on, Ok(Val::Data(vec![1])), 0, 0.0), Ok(Val::Data(vec![1]))); assert!(a.near.is_none());
    }
    const A: Changes = Changes { names: 4, contents: 8 };
    fn looked(a: &mut Ahead, path: &str, found: usi::Result<usi::Stat>, now: f64) {
        let Some((Req::Look { at, .. }, _)) = a.instead(&Req::Stat { at: path.into() }) else { panic!("it is not asked for") };
        a.leaves(); a.came(A, false, now); let want = found.clone().map(Val::Stat); assert_eq!(a.looked(at, Ok(Val::Looked { found, since: Some(A) }), now), want);
    }
    fn stat(kind: NodeKind) -> usi::Stat { usi::Stat { kind, size: 5, mtime_ms: 1.0, atime_ms: 1.0, ino: 3, mode: None, links: 1 } }
    fn file() -> usi::Result<usi::Stat> { Ok(stat(NodeKind::File)) }
    fn none(path: &str) -> usi::Result<usi::Stat> { Err(Error::new(Code::ENOENT, path)) }
    #[test] fn what_was_seen_is_not_asked_again() {
        let mut a = Ahead::default(); looked(&mut a, "/f", file(), 0.0); looked(&mut a, "/none", none("/none"), 1.0);
        for r in [Req::Stat { at: "/f".into() }, Req::LinkStat { at: "/f".into() }] { assert_eq!(a.answer(&r, 2.0), Some(Ok(Val::Stat(stat(NodeKind::File))))); }
        let gone = Some(none("/none").map(Val::Stat)); assert_eq!(a.answer(&Req::Stat { at: "/none".into() }, 2.0), gone); assert_eq!(a.answer(&Req::Open { at: "/none".into(), flags: READ }, 2.0), gone);
        assert_eq!(a.answer(&Req::Open { at: "/none".into(), flags: OpenFlags { create: true, ..READ } }, 2.0), None); assert_eq!(a.answer(&Req::Open { at: "/f".into(), flags: READ }, 2.0), None);
        assert_eq!(a.answer(&Req::LinkRead { at: "/f".into() }, 2.0), Some(Err(Error::new(Code::EINVAL, "/f")))); assert_eq!(a.answer(&Req::Stat { at: "f".into() }, 2.0), None);
    }
    #[test] fn what_was_seen_holds_until_something_changes() {
        let f = Req::Stat { at: "/f".into() }; let d = Req::Stat { at: "/d".into() }; let n = Req::Stat { at: "/none".into() };
        let new = || { let mut a = Ahead::default(); looked(&mut a, "/f", file(), 0.0); looked(&mut a, "/d", Ok(stat(NodeKind::Dir)), 0.0); looked(&mut a, "/none", none("/none"), 0.0); a };
        let knows = |a: &mut Ahead, now| [&f, &d, &n].map(|r| a.answer(r, now).is_some());
        let mut a = new(); assert_eq!(knows(&mut a, 1.0), [true; 3]); a.came(Changes { contents: 9, ..A }, false, 1.0); assert_eq!(knows(&mut a, 1.0), [false, true, true]);
        a.came(Changes { names: 5, contents: 9 }, false, 1.0); assert_eq!(knows(&mut a, 1.0), [false; 3]);
        let mut a = new(); assert_eq!(knows(&mut a, 60.0), [false; 3], "nothing was heard for a while"); a.came(A, false, 60.0); assert_eq!(knows(&mut a, 61.0), [true; 3]); a.came(A, false, 20_000.0); assert_eq!(knows(&mut a, 20_001.0), [false; 3], "long ago");
        let mut a = Ahead::default(); a.looked("/f".into(), Ok(Val::Looked { found: file(), since: None }), 0.0).unwrap(); assert_eq!(a.answer(&f, 1.0), None);
    }
    #[test] fn paths_lead_elsewhere_from_another_folder() {
        let at = |dir| At { dir, path: "f".into() }; let r = |dir| Req::Stat { at: at(dir) };
        let new = || { let mut a = Ahead::default(); a.came(A, false, 0.0); for dir in [None, Some(3), Some(5)] { a.looked(at(dir), Ok(Val::Looked { found: file(), since: Some(A) }), 0.0).unwrap(); } a };
        let knows = |a: &mut Ahead| [None, Some(3), Some(5)].map(|d| a.answer(&r(d), 1.0).is_some());
        let mut a = new(); assert_eq!(knows(&mut a), [true; 3]); a.answer(&Req::Close { fd: 3 }, 1.0); assert_eq!(knows(&mut a), [true, false, true]);
        a.answer(&Req::Chdir { path: "/x".into() }, 1.0); assert_eq!(knows(&mut a), [false; 3]);
        for q in [Req::Renumber { from: 9, to: 5 }, Req::Dup { fd: 9, to: Some(5) }] { let mut a = new(); a.answer(&q, 1.0); assert!(!knows(&mut a)[2], "{q:?}"); }
    }
    #[test] fn whoever_locks_files_closes_them_at_once() {
        let mut a = Ahead::default(); a.answer(&Req::Lock { fd: 3, kind: usi::LockKind::Process, start: 0, len: 0, to: Some(true), block: false }, 0.0);
        assert_eq!(a.instead(&Req::Open { at: "f".into(), flags: READ }), None);
    }
    #[test] fn small_pieces_are_gathered_where_asked() {
        let w = |b: &[u8]| Req::Write { fd: 2, data: b.to_vec(), at: None };
        let mut a = Ahead::default(); assert_eq!(a.answer(&w(b"a"), 0.0), None);
        a.gathers = Some(2); for b in [b"a", b"b", b"c"] { assert_eq!(a.answer(&w(b), 0.0), Some(Ok(Val::Num(1)))); }
        assert_eq!(a.leaves(), [w(b"abc")]);
        a.answer(&w(b"x"), 0.0); assert_eq!(a.answer(&w(&[b'y'; GATHERED_MAX]), 0.0), None, "a large one goes itself"); assert_eq!(a.leaves(), [w(b"x")]);
        a.answer(&w(b"last"), 0.0); a.untold.push(Req::Close { fd: 9 }); assert_eq!(a.ends(), [w(b"last")]);
    }
    /// Clang writes its list of headers (`-MF`) word by word.
    #[test] fn small_pieces_for_a_file_of_its_own_are_gathered_too() {
        let w = |fd, b: &[u8]| Req::Write { fd, data: b.to_vec(), at: None }; let new = Req::Open { at: "x.d".into(), flags: OpenFlags { read: false, write: true, create: true, truncate: true, ..READ } };
        let made = |gathers| { let mut a = Ahead { gathers, ..Ahead::default() }; a.leaves(); a.came(A, false, 0.0); a.is_open(&new, &Val::Num(7)); a };
        let mut a = made(None); assert_eq!(a.answer(&w(7, b"a"), 0.0), None, "only where asked");
        let mut a = made(Some(1)); for b in [b"a", b"b"] { assert_eq!(a.answer(&w(7, b), 0.0), Some(Ok(Val::Num(1)))); }
        assert_eq!(a.answer(&w(8, b"a"), 0.0), None, "this one was there before");
        assert_eq!(a.answer(&Req::Close { fd: 7 }, 0.0), Some(Ok(Val::Unit))); assert_eq!(a.tells(), Some(Req::Told { what: vec![w(7, b"ab"), Req::Close { fd: 7 }] }));
        assert_eq!(a.answer(&w(7, b"a"), 0.0), None, "it is closed");
    }
}
