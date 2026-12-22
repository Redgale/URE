//! Tells programs what happens to files and folders that they watch, as Linux's `inotify`. Watches go by path and move along when URE
//! renames something; URE has no second names for a file. What others change in the user's folder is told as far as the browser says so.
use super::*;
use std::{cell::OnceCell, collections::VecDeque};
use usi::Code;

pub const ACCESS: u32 = 1;
pub const MODIFY: u32 = 2;
pub const ATTRIB: u32 = 4;
pub const CLOSE_WRITE: u32 = 8;
pub const CLOSE_NOWRITE: u32 = 0x10;
pub const OPEN: u32 = 0x20;
pub const MOVED_FROM: u32 = 0x40;
pub const MOVED_TO: u32 = 0x80;
pub const CREATE: u32 = 0x100;
pub const DELETE: u32 = 0x200;
const DELETE_SELF: u32 = 0x400;
const MOVE_SELF: u32 = 0x800;
const ALL: u32 = 0xfff;
const OVERFLOW: u32 = 0x4000;
const IGNORED: u32 = 0x8000;
pub const ISDIR: u32 = 0x4000_0000;
pub const ONLYDIR: u32 = 0x0100_0000;
const MASK_CREATE: u32 = 0x1000_0000;
const MASK_ADD: u32 = 0x2000_0000;
const ONESHOT: u32 = 0x8000_0000;
/// As on Linux: how many events wait at most, and how many files a program watches.
const QUEUED: usize = 16384;
const WATCHES: usize = 65536;
/// For how long the browser may still report what URE did itself, in ms.
const ECHO_MS: f64 = 3000.0;

#[derive(Clone, Debug, PartialEq)]
struct Told { watch: i32, mask: u32, cookie: u32, name: String }
impl Told {
    /// `struct inotify_event`; the name ends with zeros up to a multiple of 16.
    fn bytes(&self) -> Vec<u8> {
        let name = usi::bytes_of(&self.name);
        let len = if name.is_empty() { 0 } else { (name.len() + 1).next_multiple_of(16) };
        let mut b = [self.watch as u32, self.mask, self.cookie, len as u32].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        b.extend(name.iter());
        b.resize(16 + len, 0);
        b
    }
}
struct Watch { path: String, mask: u32 }
/// One descriptor of `inotify_init`.
#[derive(Default)]
pub struct Watcher { queue: RefCell<VecDeque<Told>>, watches: RefCell<BTreeMap<i32, Watch>>, last: Cell<i32>, pub changed: Waiters }
impl Watcher {
    pub fn add(&self, path: String, mask: u32) -> Result<i32> {
        if mask & ALL == 0 || mask & MASK_ADD != 0 && mask & MASK_CREATE != 0 { return Err(Code::EINVAL.into()); }
        let mut all = self.watches.borrow_mut();
        if let Some((id, w)) = all.iter_mut().find(|(_, w)| w.path == path) {
            if mask & MASK_CREATE != 0 { return Err(Code::EEXIST.into()); }
            w.mask = if mask & MASK_ADD != 0 { w.mask | mask } else { mask };
            return Ok(*id);
        }
        if all.len() >= WATCHES { return Err(Code::ENOSPC.into()); }
        self.last.set(self.last.get() + 1);
        all.insert(self.last.get(), Watch { path, mask });
        Ok(self.last.get())
    }
    pub fn remove(&self, id: i32) -> Result<()> {
        self.watches.borrow_mut().remove(&id).ok_or(Code::EINVAL)?;
        self.push(Told { watch: id, mask: IGNORED, cookie: 0, name: String::new() });
        Ok(())
    }
    fn push(&self, t: Told) {
        let mut q = self.queue.borrow_mut();
        // The same again says nothing new.
        if q.back() == Some(&t) { return; }
        let full = Told { watch: -1, mask: OVERFLOW, cookie: 0, name: String::new() };
        if q.len() < QUEUED { q.push_back(t); } else if q.back() != Some(&full) { q.push_back(full); }
        drop(q);
        self.changed.wake();
    }
    fn tell(&self, id: i32, mask: u32, cookie: u32, name: &str) {
        let Some(wanted) = self.watches.borrow().get(&id).map(|w| w.mask) else { return };
        if mask & wanted & ALL == 0 { return; }
        self.push(Told { watch: id, mask, cookie, name: name.into() });
        if wanted & ONESHOT != 0 { self.remove(id).ok(); }
    }
    fn on(&self, path: &str) -> Option<i32> { self.watches.borrow().iter().find(|(_, w)| w.path == path).map(|(id, _)| *id) }
    pub fn readable(&self) -> bool { !self.queue.borrow().is_empty() }
    /// How many bytes wait.
    pub fn len(&self) -> usize { self.queue.borrow().iter().map(|t| t.bytes().len()).sum() }
    /// As many events as fit. EINVAL: not even the first does.
    pub fn take(&self, room: usize) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut q = self.queue.borrow_mut();
        while let Some(b) = q.front().map(Told::bytes) {
            if out.len() + b.len() > room { if out.is_empty() { return Err(Code::EINVAL.into()); } break; }
            out.extend(b);
            q.pop_front();
        }
        Ok(out)
    }
}

/// Everyone who watches something.
#[derive(Default)]
pub struct Watchers { all: RefCell<Vec<Weak<Watcher>>>, cookie: Cell<u32>, /** What URE did itself lately: whether something is at a path since, and when. */ own: RefCell<BTreeMap<String, (bool, f64)>>, clock: OnceCell<Rc<dyn Clock>>, /** What others did, to be looked at one after the other, and whether somebody does. */ reports: RefCell<VecDeque<(String, vfs::Outside)>>, busy: Cell<bool> }
impl Watchers {
    pub fn new(clock: Rc<dyn Clock>) -> Rc<Watchers> { let w = Watchers::default(); w.clock.set(clock).ok(); Rc::new(w) }
    pub fn open(&self) -> Rc<Watcher> { let w = Rc::<Watcher>::default(); self.all.borrow_mut().push(Rc::downgrade(&w)); w }
    fn each(&self) -> Vec<Rc<Watcher>> {
        // Nearly always there are none.
        if self.all.borrow().is_empty() { return vec![]; }
        let mut all = self.all.borrow_mut();
        all.retain(|w| w.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    }
    pub fn any(&self) -> bool { !self.each().is_empty() }
    /// Whether somebody wants to know of one of these about a path.
    pub fn wanted(&self, path: &str, bits: u32) -> bool {
        let parent = path::dirname(path);
        self.each().iter().any(|w| w.watches.borrow().values().any(|w| w.mask & bits != 0 && (w.path == path || w.path == parent)))
    }
    pub fn tell(&self, path: &str, mask: u32) { self.send(path, mask, 0); }
    fn send(&self, path: &str, mask: u32, cookie: u32) {
        let all = self.each();
        if all.is_empty() { return; }
        if mask & (CREATE | DELETE | MOVED_FROM | MOVED_TO) != 0 { self.note(path, mask & (CREATE | MOVED_TO) != 0); }
        for w in all {
            if path != "/" && let Some(id) = w.on(path::dirname(path)) { w.tell(id, mask, cookie, path::basename(path)); }
            // That something came or went, only its folder tells.
            if mask & (CREATE | DELETE | MOVED_FROM | MOVED_TO) == 0 && let Some(id) = w.on(path) { w.tell(id, mask, cookie, ""); }
        }
    }
    /// Whether the caller is to begin with `reported`.
    pub fn report(&self, path: &str, what: vfs::Outside) -> bool { self.reports.borrow_mut().push_back((path.into(), what)); !self.busy.replace(true) }
    pub fn reported(&self) -> Option<(String, vfs::Outside)> { let next = self.reports.borrow_mut().pop_front(); self.busy.set(next.is_some()); next }
    fn now(&self) -> f64 { self.clock.get().map_or(0.0, |c| c.now_ms()) }
    fn note(&self, path: &str, there: bool) {
        let (now, mut own) = (self.now(), self.own.borrow_mut());
        if own.len() > 4096 { own.retain(|_, (_, t)| now - *t < ECHO_MS); }
        own.insert(path.into(), (there, now));
    }
    /// Whether this only repeats what URE did.
    pub fn echo(&self, path: &str, there: bool) -> bool { self.own.borrow().get(path).is_some_and(|(is, t)| *is == there && self.now() - t < ECHO_MS) }
    pub fn gone(&self, path: &str, dir: bool) {
        for w in self.each() { if !dir && let Some(id) = w.on(path) { w.tell(id, ATTRIB, 0, ""); } }
        self.tell(path, DELETE | if dir { ISDIR } else { 0 });
        for w in self.each() { if let Some(id) = w.on(path) { w.tell(id, DELETE_SELF, 0, ""); w.remove(id).ok(); } }
    }
    pub fn renamed(&self, from: &str, to: &str, dir: bool) {
        let all = self.each();
        if all.is_empty() || from == to { return; }
        self.cookie.set(self.cookie.get().wrapping_add(1).max(1));
        let bit = if dir { ISDIR } else { 0 };
        self.send(from, MOVED_FROM | bit, self.cookie.get());
        self.send(to, MOVED_TO | bit, self.cookie.get());
        for w in all {
            let replaced = w.on(to);
            if let Some(id) = replaced && !dir { w.tell(id, ATTRIB, 0, ""); }
            let mut moved = None;
            for (id, x) in w.watches.borrow_mut().iter_mut().filter(|(id, _)| Some(**id) != replaced) {
                if x.path == from { moved = Some(*id); }
                if path::within(&x.path, from) { x.path = format!("{to}{}", &x.path[from.len()..]); }
            }
            if let Some(id) = moved { w.tell(id, MOVE_SELF, 0, ""); }
            if let Some(id) = replaced { w.tell(id, DELETE_SELF, 0, ""); w.remove(id).ok(); }
        }
    }
}

impl Kernel {
    /// Another program than URE changed the user's folder, or it was URE itself: the browser does not tell which.
    pub(super) async fn outside(&self, path: String, what: vfs::Outside) {
        let w = &self.watchers;
        if !w.wanted(&path, ALL) { return; }
        match what {
            vfs::Outside::Modified => if self.vfs.foreign(&path).await { w.tell(&path, MODIFY); w.tell(&path, CLOSE_WRITE); }
            vfs::Outside::Appeared if !w.echo(&path, true) => if let Ok(s) = self.vfs.stat(&path).await {
                if s.kind == NodeKind::Dir { return w.tell(&path, CREATE | ISDIR); }
                w.tell(&path, CREATE);
                if self.vfs.foreign(&path).await { w.tell(&path, MODIFY); w.tell(&path, CLOSE_WRITE); }
            }
            vfs::Outside::Gone if !w.echo(&path, false) && self.vfs.stat(&path).await.is_err() => w.gone(&path, false),
            _ => {}
        }
    }
}
