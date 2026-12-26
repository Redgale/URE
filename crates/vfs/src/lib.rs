//! Write-back filesystem over slow, atomic-per-file storage (see ADR 0002).
//! Contents live in memory until committed; every change is journalled first.

mod backend;
mod journal;
mod links;
mod modes;
mod times;
pub mod names;
pub mod path;

pub use backend::{Backend, BackendStat, Blob, Heard, MemoryBackend, Outside};
pub use journal::{JournalStore, MemoryJournal};

use futures::{FutureExt, future::LocalBoxFuture, lock::Mutex, stream::{self, StreamExt}};
use journal::{Base, Rec, crc32};
use times::Time;
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::{Rc, Weak}};
use usi::{Changes, Code, DirEntry, Error, NodeKind, OpenFlags, Result, Stat};

/// Files up to this size are not copied at once when the browser cannot move them.
const MOVED_LATER_MAX: u64 = 16 << 20;
/// Files up to this size that a program has just made are not even moved by the browser: writing them again costs no more.
const AT_ONCE_MAX: u64 = 1 << 20;
/// How long after its last change a file counts as one that a program is still making.
const AT_WORK_MS: f64 = 5000.0;
/// Nor are they when this much waits to be saved already.
const UNSAVED_MAX: u64 = 256 << 20;
/// The time of a folder that nobody knows: the beginning of 1980, as on a FAT disk. ZIP files cannot hold earlier ones.
const NO_TIME_MS: f64 = 315_619_200_000.0;
const WHOLE_FILE_MAX: u64 = 8 << 20;
/// Larger files are read and kept in parts of this size: programs like Java read a little here and there in very large ones.
const PART: u64 = 256 << 10;
/// How many are read at once where a program goes through a file from one end to the other.
const PARTS_AHEAD: u64 = 4;
const CLEAN_CACHE_MAX: usize = 64 << 20;
const COMMITS_AT_ONCE: usize = 8;
/// Small files are saved so many at once, as Chrome lets most kinds wait about 50 ms, whatever else it does (ADR 0002).
const SMALL_AT_ONCE: usize = 64;
/// So many while a program goes on working with files, whose own questions to the browser have to queue behind these.
const SMALL_MEANWHILE: usize = 12;
const SMALL_MAX: u64 = 256 << 10;
const OPEN_FILE_DELAY_MS: f64 = 2000.0;
/// While a program goes on changing files, saving waits for a pause, so that it does not hold the program up: so many times the usual delay at most,
const PATIENCE: f64 = 20.0;
const TELLING_MS: f64 = 100.0;
/// and not when this much waits already. The journal has it all meanwhile.
const WAITING_MAX: u64 = 64 << 20;
/// The journal may get so long before what is saved is taken out of it, if there is a file that the browser will not save.
const JOURNAL_MAX: u64 = 64 << 20;
pub const RECOVERED_DIR: &str = "/.ure/recovered";

pub trait Clock {
    fn now_ms(&self) -> f64;
    /// The same, but finer, and it never goes back: for lengths of time.
    fn steady_ms(&self) -> f64 { self.now_ms() }
    fn after(&self, ms: f64, f: LocalBoxFuture<'static, ()>);
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unsaved { pub files: usize, pub bytes: u64, /** Why saving is failing, if it is. */ pub blocked: Option<String> }
#[derive(Debug, Default)]
pub struct RecoveryReport { pub restored: Vec<String>, /** (path, where our version was saved) */ pub conflicts: Vec<(String, String)> }
/// Of so many files URE knows how it left them.
const KNOWN_MAX: usize = 4096;
pub struct Options { pub flush_delay_ms: f64, pub on_unsaved: Option<Box<dyn Fn(Unsaved)>> }

/// An open or recently used file.
pub struct Node { pub ino: u64, st: RefCell<State>, /** Held while committing, moving or deleting. */ busy: Mutex<()> }
pub type NodeRef = Rc<Node>;
#[derive(Default)]
struct State {
    /// None once unlinked: still usable through open descriptors, never written back.
    path: Option<String>, /** The mode that it had then, or was given since. */ last_mode: Option<u16>,
    data: Option<Vec<u8>>,
    /// Committed contents not loaded yet. `size` applies while `data` is None.
    blob: Option<Rc<dyn Blob>>, size: u64, /** Parts of a large file by their number, with when they were last used. */ parts: HashMap<u64, (u64, Vec<u8>)>,
    mtime_ms: f64, /** What a program or a move said instead of `mtime_ms`, and whether it is to be kept. */ set_time: Option<(f64, bool)>, /** When it was read, as a program said. */ read_ms: Option<f64>, /** A program made it and has it open. */ new: bool, refs: u32, dirty: bool, generation: u64, journal_id: u64, /** When a program last changed it. */ changed_ms: f64,
    /// Backend state these contents started from; detects outside edits.
    base: Base,
}
impl State {
    fn size(&self) -> u64 { self.data.as_ref().map_or(self.size, |d| d.len() as u64) }
    fn kept(&self) -> usize { self.parts.values().map(|p| p.1.len()).sum() }
}
impl Node {
    pub fn size(&self) -> u64 { self.st.borrow().size() }
    pub fn mtime_ms(&self) -> f64 { let s = self.st.borrow(); s.set_time.map_or(s.mtime_ms, |t| t.0) }
    pub fn path(&self) -> Option<String> { self.st.borrow().path.clone() }
}

#[derive(Clone)]
pub struct Vfs(Rc<Inner>);
/// The filesystem itself; `Vfs` is a shared handle to it.
pub struct Inner {
    me: Weak<Inner>,
    backend: Rc<dyn Backend>, journal: Rc<dyn JournalStore>, clock: Rc<dyn Clock>, options: Options,
    nodes: RefCell<HashMap<String, NodeRef>>,
    inos: RefCell<HashMap<String, u64>>, next_ino: Cell<u64>, next_journal: Cell<u64>, /** Bytes in the journal. */ logged: Cell<u64>, part_uses: Cell<u64>, own: Cell<Changes>, /** What storage told of last. It does not tell while the browser is late, and the sum must not go back then. */ others: Cell<Changes>, changing: Cell<u32>, /** At least how many bytes of closed, unchanged files are in memory. */ spare: Cell<usize>,
    /// How URE left files lately, or how it was told that others did.
    known: RefCell<HashMap<String, Base>>,
    /// Serialises changes to the namespace and node table.
    names: Mutex<()>, syncing: Mutex<()>,
    links: links::Links, modes: modes::Modes, times: times::Times,
    told: RefCell<Option<Unsaved>>, telling: Cell<bool>, timer: Cell<(u64, f64)>, /** When something was changed last, and since when it waits to be saved. */ last_change: Cell<f64>, waiting: Cell<Option<f64>>, blocked: RefCell<Option<String>>,
}
impl std::ops::Deref for Vfs { type Target = Inner; fn deref(&self) -> &Inner { &self.0 } }

fn ignore(r: Result<()>, code: Code) -> Result<()> { match r { Err(e) if e.code == code => Ok(()), r => r } }
fn err<T>(code: Code, path: &str) -> Result<T> { Err(Error::new(code, path)) }

impl Vfs {
    pub fn new(backend: Rc<dyn Backend>, journal: Rc<dyn JournalStore>, clock: Rc<dyn Clock>, options: Options) -> Vfs {
        Vfs(Rc::new_cyclic(|me| Inner { me: me.clone(), backend, journal, clock, options, nodes: Default::default(), inos: Default::default(), next_ino: Cell::new(2), next_journal: Cell::new(1), logged: Cell::default(), part_uses: Cell::new(0), own: Default::default(), others: Default::default(), changing: Default::default(), spare: Cell::new(0),
            known: Default::default(), names: Mutex::new(()), syncing: Mutex::new(()), links: Default::default(), modes: Default::default(), times: Default::default(), told: Default::default(), telling: Default::default(), timer: Cell::new((0, f64::INFINITY)), last_change: Cell::new(0.0), waiting: Cell::new(None), blocked: RefCell::new(None) }))
    }
}

/// Something is being changed, until this is dropped.
struct Changing<'a>(&'a Inner);
impl Drop for Changing<'_> { fn drop(&mut self) { self.0.count(true); self.0.changing.set(self.0.changing.get() - 1); } }

impl Inner {
    fn count(&self, names: bool) { let mut c = self.own.get(); if names { c.names = c.names.wrapping_add(1); } c.contents = c.contents.wrapping_add(1); self.own.set(c); }
    /// For whatever makes, removes or moves something. What is seen meanwhile is not to be relied on. Saving waits as for writing: it would delay
    /// a program that removes many files, by saving those that it is about to remove.
    fn change(&self) -> Changing<'_> { self.last_change.set(self.clock.now_ms()); self.changing.set(self.changing.get() + 1); self.count(true); Changing(self) }
    /// Whether whoever opens this file would wait until it has arrived.
    pub fn on_its_way(&self, path: &str) -> bool { self.backend.on_its_way(path) }
    /// How often anything has changed.
    pub fn changes(&self) -> Changes { let (a, b) = (self.own.get(), self.backend.changes().unwrap_or(self.others.get())); self.others.set(b); Changes { names: a.names.wrapping_add(b.names), contents: a.contents.wrapping_add(b.contents) } }
    /// The same, if what is seen now will be true for as long as this number stays.
    pub fn lasting(&self) -> Option<Changes> { (self.changing.get() == 0 && self.backend.changes().is_some()).then(|| self.changes()) }
    /// The number that `stat` gives for a path.
    pub fn ino(&self, path: &str) -> u64 {
        if path == "/" { return 1; }
        *self.inos.borrow_mut().entry(path.into()).or_insert_with(|| { let i = self.next_ino.get(); self.next_ino.set(i + 1); i })
    }
    fn known(&self, path: &str, st: &BackendStat) { let mut k = self.known.borrow_mut(); if k.len() >= KNOWN_MAX { k.clear(); } k.insert(path.into(), Base::of(st)); }
    pub fn on_outside(&self, heard: Heard) { self.backend.on_outside(heard); }
    /// Whether a file is not as URE left it. Says so once for each change.
    pub async fn foreign(&self, path: &str) -> bool {
        let Ok(st) = self.backend.stat(path).await else { return false };
        let ours = st.kind == NodeKind::Dir || self.known.borrow().get(path).is_some_and(|b| b.matches(&st)) || self.time(path, st.mtime_ms).is_some();
        if !ours { self.known(path, &st); }
        !ours
    }
    /// Notes when a folder changed, which storage does not say.
    fn changed(&self, folder: &str) { self.put_time(folder, Time { ms: self.clock.now_ms(), basis: 0.0, read: None, kept: false }); }
    fn move_ino(&self, from: &str, to: &str) { let i = self.ino(from); let mut m = self.inos.borrow_mut(); m.remove(from); m.insert(to.into(), i); drop(m); self.move_mode(from, to); }
    fn node(&self, path: &str) -> Option<NodeRef> { self.nodes.borrow().get(path).cloned() }
    fn log(&self, rec: Rec) { let r = rec.encode(); self.logged.set(self.logged.get() + r.len() as u64); self.journal.append(r); }

    // ---- Recovery ----

    /// Replays unsaved changes left by a crash. Call once, before anything else.
    pub async fn recover(&self) -> Result<RecoveryReport> {
        let (mut report, mut refused) = (RecoveryReport::default(), vec![]);
        for f in journal::pending(self.journal.load().await?) {
            let (stat, disk) = match self.backend.open(&f.path).await {
                Ok((s, b)) => (Some(s), b.read(0, s.size).await?),
                // Something else is there now, or nothing.
                Err(e) if matches!(e.code, Code::ENOENT | Code::ENOTDIR | Code::EISDIR) => (None, vec![]),
                Err(e) => return Err(e),
            };
            let mut data = disk.clone();
            for op in &f.ops { op.apply(&mut data); }
            if stat.is_some() && data == disk { continue; }
            let sum = (crc32(&[&disk]), disk.len() as u64);
            if stat.is_some_and(|s| f.base.matches(&s) || f.prepared.contains(&sum)) {
                match self.backend.write(&f.path, &data).await { Err(e) if of_folder(&e) => return Err(e), Err(_) => refused.push((f.path.clone(), data)), Ok(_) => {} }
                report.restored.push(f.path);
            } else {
                let to = self.place_for_copy(&f.path).await?;
                match self.backend.write(&to, &data).await { Err(e) if of_folder(&e) => return Err(e), Err(_) => refused.push((to.clone(), data)), Ok(_) => {} }
                report.conflicts.push((f.path, to));
            }
        }
        self.journal.reset(); self.logged.set(0);
        // What the browser will not save stays what it was, unsaved: in the journal at once, and as a changed file below.
        let mut held = vec![];
        for (path, data) in &refused {
            let id = self.next_journal.replace(self.next_journal.get() + 1); held.push(id);
            self.log(Rec::Begin { id, path: path.clone(), base: Base::none() });
            self.log(Rec::Truncate { id, size: 0 });
            self.log(Rec::Write { id, at: 0, data: data.clone() });
        }
        self.load_links().await?; self.load_modes().await?; self.load_times().await?;
        for ((path, data), id) in refused.into_iter().zip(held) {
            let f = self.open(&path, OpenFlags { write: true, create: true, truncate: true, ..OpenFlags::default() }).await?;
            self.write(&f, Some(0), &data).await?;
            self.log(Rec::End { id }); self.release(f);
        }
        Ok(report)
    }
    async fn keep_copy(&self, path: &str, data: &[u8]) -> Result<()> { let to = self.place_for_copy(path).await?; self.backend.write(&to, data).await?; Ok(()) }
    async fn place_for_copy(&self, path: &str) -> Result<String> {
        let _change = self.change();
        ignore(self.backend.mkdir("/.ure").await, Code::EEXIST)?;
        ignore(self.backend.mkdir(RECOVERED_DIR).await, Code::EEXIST)?;
        let mut stamp = self.clock.now_ms() as u64;
        loop {
            let to = format!("{RECOVERED_DIR}/{stamp}-{}", path::basename(path));
            match self.backend.stat(&to).await { Ok(_) => stamp += 1, Err(e) if e.code == Code::ENOENT => return Ok(to), Err(e) => return Err(e) }
        }
    }

    // ---- Files ----

    pub async fn open(&self, path: &str, flags: OpenFlags) -> Result<NodeRef> {
        let _names = self.names.lock().await;
        let path = &*self.real(path);
        if self.is_link(path) { return err(if flags.create && flags.exclusive { Code::EEXIST } else { Code::ELOOP }, path); }
        // `empty`: nobody else can have seen it yet.
        let (mut made, mut empty) = (false, false);
        let existing = self.node(path).filter(|n| n.st.borrow().dirty);
        let node = if let Some(n) = existing {
            if flags.create && flags.exclusive { return err(Code::EEXIST, path); }
            n
        } else {
            // Who only reads may get what was there a moment ago. A new file needs no question whether it is there: creating it tells.
            let found = if flags.write || flags.truncate {
                let absent = flags.create && self.backend.glance(path).await.is_err_and(|e| e.code == Code::ENOENT);
                if absent { err(Code::ENOENT, path) } else { self.backend.open(path).await }
            } else { self.backend.glance_open(path).await };
            if found.is_ok() && (flags.write || flags.truncate) { self.backend.may_write(path).await?; }
            let (st, blob) = match found.map(|(s, b)| (s, Some(b))) {
                Ok(_) if flags.create && flags.exclusive => return err(Code::EEXIST, path),
                Err(e) if e.code == Code::EISDIR && flags.create && flags.exclusive => return err(Code::EEXIST, path),
                Err(e) if e.code == Code::ENOENT && flags.create => {
                    let _change = self.change();
                    let st = match self.backend.create_file(path).await { Err(e) if e.code == Code::EISDIR && flags.exclusive => return err(Code::EEXIST, path), r => r? };
                    if st.size == 0 { self.known(path, &st); }
                    self.born(path, flags.mode, false); made = flags.mode.is_some(); empty = st.size == 0;
                    // Somebody else made it since anyone looked. Of an empty file that cannot be told.
                    if st.size > 0 && flags.exclusive { return err(Code::EEXIST, path); }
                    self.changed(path::dirname(path)); if st.size == 0 { (st, None) } else { self.backend.open(path).await.map(|(s, b)| (s, Some(b)))? } 
                }
                r => r?,
            };
            let node = self.nodes.borrow_mut().entry(path.into()).or_insert_with(|| Rc::new(Node { ino: self.ino(path), st: RefCell::new(State { path: Some(path.into()), base: Base::none(), ..State::default() }), busy: Mutex::new(()) })).clone();
            {
                // The file may have been written through another descriptor while we waited.
                let mut s = node.st.borrow_mut();
                if !s.dirty && !s.base.matches(&st) { s.base = Base::of(&st); s.data = None; s.parts.clear(); s.blob = blob; s.size = st.size; s.mtime_ms = st.mtime_ms; }
            }
            node
        };
        { let mut s = node.st.borrow_mut(); s.refs += 1; s.new |= made; }
        // A file that was empty already becomes newer too, as on Linux: `: > stamp`.
        if flags.truncate && !(empty && node.size() == 0) { self.truncate(&node, 0).await?; }
        Ok(node)
    }
    pub fn release(&self, node: NodeRef) {
        let (save, new) = { let mut s = node.st.borrow_mut(); s.refs -= 1; (s.dirty && s.path.is_some(), s.refs == 0 && std::mem::take(&mut s.new)) };
        if new { self.settle_mode(&node); }
        if save { return self.schedule(self.options.flush_delay_ms); }
        let (kept, unread) = {
            let s = node.st.borrow();
            if s.refs > 0 || s.dirty { return; }
            // Nobody has read any of it: then nothing of it is worth keeping.
            let unread = if s.data.is_none() && s.kept() == 0 && node.busy.try_lock().is_some() { s.path.clone() } else { None };
            (s.data.as_ref().map_or(0, Vec::len) + s.kept(), unread)
        };
        if let Some(p) = unread { let mut all = self.nodes.borrow_mut(); if all.get(&p).is_some_and(|n| Rc::ptr_eq(n, &node)) { all.remove(&p); } }
        self.spare.set(self.spare.get() + kept);
        if self.spare.get() > CLEAN_CACHE_MAX { self.evict(); }
    }
    /// How many bytes of unchanged files are in memory.
    pub fn cached(&self) -> usize { self.nodes.borrow().values().map(|n| { let s = n.st.borrow(); if s.dirty { 0 } else { s.data.as_ref().map_or(0, Vec::len) + s.kept() } }).sum() }
    /// Looks at all files, so not at every occasion. Makes room for the next ones too.
    fn evict(&self) {
        let limit = if self.cached() > CLEAN_CACHE_MAX { CLEAN_CACHE_MAX / 4 * 3 } else { CLEAN_CACHE_MAX };
        let mut total = 0;
        self.nodes.borrow_mut().retain(|_, n| {
            let s = n.st.borrow();
            if s.refs > 0 || s.dirty || n.busy.try_lock().is_none() { return true; }
            let kept = s.data.as_ref().map_or(0, Vec::len) + s.kept();
            if s.data.is_none() && kept == 0 { return false; }
            total += kept;
            if total <= limit { return true; }
            total -= kept;
            false
        });
        self.spare.set(total);
    }
    async fn load(&self, node: &Node) -> Result<()> {
        let (blob, size, path) = { let s = node.st.borrow(); if s.data.is_some() { return Ok(()); } (s.blob.clone(), s.size, s.path.clone()) };
        let read = match &blob { Some(b) => b.read(0, size).await, None => Ok(vec![]) };
        let (bytes, st) = match (read, path) {
            // It was changed outside URE since it was opened, and nobody has read any of it yet: then it is read as it is now.
            (Err(e), Some(p)) => { let Ok((s, b)) = self.backend.open(&p).await else { return Err(e) }; (b.read(0, s.size).await?, Some(s)) }
            (r, _) => (r?, None),
        };
        let mut s = node.st.borrow_mut();
        if let Some(st) = st && s.data.is_none() { s.base = Base::of(&st); s.mtime_ms = st.mtime_ms; }
        if s.data.is_none() { s.data = Some(bytes); s.blob = None; s.parts.clear(); }
        Ok(())
    }
    pub async fn read(&self, node: &Node, at: u64, len: usize) -> Result<Vec<u8>> {
        let ends = || at.saturating_add(len as u64).min(node.size());
        let end = ends();
        if at >= end { return Ok(vec![]); }
        let blob = { let s = node.st.borrow(); if s.data.is_none() && s.size > WHOLE_FILE_MAX { s.blob.clone() } else { None } };
        if let Some(blob) = blob { return self.read_parts(node, blob, at, end).await; }
        self.load(node).await?;
        // Loading may have found another size.
        let end = ends();
        let s = node.st.borrow();
        let d = s.data.as_deref().unwrap_or_default();
        Ok(d[(at as usize).min(d.len())..(end as usize).min(d.len())].to_vec())
    }
    async fn read_parts(&self, node: &Node, blob: Rc<dyn Blob>, at: u64, end: u64) -> Result<Vec<u8>> {
        let now = self.part_uses.replace(self.part_uses.get() + 1);
        let mut out = Vec::with_capacity((end - at) as usize);
        let within = |n: u64, len: usize| (at.max(n * PART) - n * PART) as usize..((end - n * PART) as usize).min(len);
        let (from, to, size) = {
            let mut s = node.st.borrow_mut();
            let (mut n, last) = (at / PART, (end - 1) / PART);
            while n <= last && let Some((used, p)) = s.parts.get_mut(&n) { *used = now; out.extend_from_slice(&p[within(n, p.len())]); n += 1; }
            if n > last { return Ok(out); }
            let mut to = last;
            if n > 0 && s.parts.contains_key(&(n - 1)) { while to + 1 < n + PARTS_AHEAD && !s.parts.contains_key(&(to + 1)) { to += 1; } }
            (n, to, s.size)
        };
        let bytes = blob.read(from * PART, ((to + 1) * PART).min(size)).await?;
        let fresh = bytes.chunks(PART as usize).zip(from..);
        for (p, n) in fresh.clone().take_while(|(_, n)| n * PART < end) { out.extend_from_slice(&p[within(n, p.len())]); }
        let mut s = node.st.borrow_mut();
        // While we waited, the file may have become another one, or have been changed.
        if s.blob.as_ref().is_some_and(|b| Rc::ptr_eq(b, &blob)) { s.parts.extend(fresh.map(|(p, n)| (n, (now, p.to_vec())))); drop(s); self.forget_parts(); }
        Ok(out)
    }
    /// Lets go of the parts that nobody used for the longest time, once there are too many.
    fn forget_parts(&self) {
        let nodes = self.nodes.borrow();
        let total: usize = nodes.values().map(|n| n.st.borrow().kept()).sum();
        if total <= CLEAN_CACHE_MAX { return; }
        let mut all: Vec<(u64, usize)> = nodes.values().flat_map(|n| n.st.borrow().parts.values().map(|(used, p)| (*used, p.len())).collect::<Vec<_>>()).collect();
        all.sort_unstable();
        let (mut gone, mut until) = (0, 0);
        for (used, len) in all { if total - gone <= CLEAN_CACHE_MAX / 4 * 3 { break; } gone += len; until = used; }
        for n in nodes.values() { n.st.borrow_mut().parts.retain(|_, (used, _)| *used > until); }
    }
    fn touch(&self, node: &Node) {
        let mut s = node.st.borrow_mut();
        if !s.dirty {
            s.dirty = true;
            s.journal_id = self.next_journal.replace(self.next_journal.get() + 1);
            if let Some(p) = &s.path { self.log(Rec::Begin { id: s.journal_id, path: p.clone(), base: s.base }); }
        }
        self.count(false);
        s.generation += 1; s.mtime_ms = self.clock.now_ms(); s.changed_ms = s.mtime_ms; s.set_time = None;
        self.last_change.set(s.mtime_ms);
        let linked = s.path.is_some();
        drop(s);
        if linked { self.schedule(self.options.flush_delay_ms.max(OPEN_FILE_DELAY_MS)); self.notify(); }
    }
    /// Writes at an offset, or at the end when `at` is None. Returns the offset after the write.
    pub async fn write(&self, node: &Node, at: Option<u64>, bytes: &[u8]) -> Result<u64> {
        self.load(node).await?;
        let start = at.unwrap_or_else(|| node.size());
        if bytes.is_empty() { return Ok(start); }
        let end = start.saturating_add(bytes.len() as u64);
        self.touch(node);
        let mut s = node.st.borrow_mut();
        let d = s.data.get_or_insert_default();
        if end > d.len() as u64 { resize(d, end)?; }
        d[start as usize..end as usize].copy_from_slice(bytes);
        if s.path.is_some() { self.log(Rec::Write { id: s.journal_id, at: start, data: bytes.to_vec() }); }
        Ok(end)
    }
    pub async fn truncate(&self, node: &Node, size: u64) -> Result<()> {
        if size == 0 { let mut s = node.st.borrow_mut(); s.data = Some(vec![]); s.blob = None; s.parts.clear(); } else { self.load(node).await?; }
        resize(node.st.borrow_mut().data.get_or_insert_default(), size)?;
        self.touch(node);
        let s = node.st.borrow();
        if s.path.is_some() { self.log(Rec::Truncate { id: s.journal_id, size }); }
        Ok(())
    }

    // ---- Namespace ----

    /// Of a symbolic link: of itself. Whoever wants what it leads to asks `follow` first.
    pub async fn stat(&self, path: &str) -> Result<Stat> { self.stat_with(path, true).await }
    /// Like `stat`, but changes made outside URE may take a moment to show. Much faster for programs that look at the same files repeatedly.
    pub async fn look(&self, path: &str) -> Result<Stat> { self.stat_with(path, false).await }
    async fn stat_with(&self, path: &str, fresh: bool) -> Result<Stat> {
        let path = &*self.real(path);
        if let Some(s) = self.stat_link(path) { return Ok(s); }
        let unsaved = || self.node(path).filter(|n| n.st.borrow().dirty).map(|n| Stat { kind: NodeKind::File, size: n.size(), mtime_ms: n.mtime_ms(), atime_ms: n.st.borrow().read_ms.unwrap_or_else(|| n.mtime_ms()), ino: n.ino, mode: self.mode_of(path, &n), links: self.count_names(path) });
        if let Some(s) = unsaved() { return Ok(s); }
        let before = self.times.get(path);
        let s = if fresh { self.backend.stat(path).await? } else { self.backend.glance(path).await? };
        // Meanwhile it may have been written, and even saved. Then the browser's time is not yet known for what it is, or no longer.
        if s.kind == NodeKind::File && let Some(s) = unsaved() { return Ok(s); }
        let set = self.time(path, s.mtime_ms).or(before.filter(|t| t.basis == s.mtime_ms));
        let unknown = s.kind == NodeKind::Dir && s.mtime_ms == 0.0;
        let mode = if s.kind == NodeKind::File { self.mode_seen(path, &s).await } else { self.mode(path) };
        let mtime_ms = set.map_or(if unknown { NO_TIME_MS } else { s.mtime_ms }, |t| t.ms);
        Ok(Stat { kind: s.kind, size: s.size, mtime_ms, atime_ms: set.and_then(|t| t.read).unwrap_or(mtime_ms), ino: self.ino(path), mode, links: self.count_names(path) })
    }
    /// Like `stat`, for an open file: needs no question to storage.
    pub fn stat_open(&self, n: &Node) -> Stat {
        let set = { let s = n.st.borrow(); if s.dirty { None } else { s.path.as_ref().and_then(|p| self.time(p, s.mtime_ms)) } };
        let (mtime_ms, read) = match set { Some(t) => (t.ms, t.read), None => (n.mtime_ms(), n.st.borrow().read_ms) };
        Stat { kind: NodeKind::File, size: n.size(), mtime_ms, atime_ms: read.unwrap_or(mtime_ms), ino: n.ino, mode: match n.path() { Some(p) => self.mode_of(&p, n), None => n.st.borrow().last_mode }, links: n.path().map_or(0, |p| self.count_names(&p)) }
    }
    pub async fn readdir(&self, path: &str) -> Result<Vec<DirEntry>> { let l = self.backend.list(path).await?; self.entries(path, l).await }
    /// What `look` is to `stat`.
    pub async fn look_in(&self, path: &str) -> Result<Vec<DirEntry>> { let l = self.backend.glance_list(path).await?; self.entries(path, l).await }
    async fn entries(&self, path: &str, mut names: Vec<(String, NodeKind)>) -> Result<Vec<DirEntry>> {
        self.list_links(path, &mut names).await;
        let mut l: Vec<_> = names.into_iter().map(|(name, kind)| { let ino = self.ino(&self.real(&path::join(path, &name))); DirEntry { name, kind, ino } }).collect();
        l.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(l)
    }
    pub async fn mkdir(&self, path: &str) -> Result<()> { self.make_dir(path, None).await }
    pub async fn make_dir(&self, path: &str, mode: Option<u16>) -> Result<()> { let _change = self.change(); let _g = self.names.lock().await; if path == "/" || self.is_link(path) { return err(Code::EEXIST, path); } self.backend.mkdir(path).await?; self.forget_links(path); self.forget_modes(path); self.born(path, mode, true); self.changed(path); self.changed(path::dirname(path)); Ok(()) }
    pub async fn mkdirp(&self, path: &str) -> Result<()> {
        let mut p = String::new();
        for part in path.split('/').filter(|s| !s.is_empty()) { p = format!("{p}/{part}"); ignore(self.mkdir(&p).await, Code::EEXIST)?; }
        Ok(())
    }
    pub async fn rmdir(&self, path: &str) -> Result<()> {
        let _change = self.change();
        let _g = self.names.lock().await;
        if path == "/" { return err(Code::EBUSY, path); }
        if self.is_link(path) { return err(Code::ENOTDIR, path); }
        if self.backend.stat(path).await?.kind != NodeKind::Dir { return err(Code::ENOTDIR, path); }
        if self.has_links(path) || !self.backend.list(path).await?.is_empty() { return err(Code::ENOTEMPTY, path); }
        self.backend.remove(path).await?;
        self.forget_links(path); self.forget_modes(path);
        self.inos.borrow_mut().remove(path); self.drop_mode(path); self.drop_time(path); self.changed(path::dirname(path));
        Ok(())
    }
    pub async fn unlink(&self, path: &str) -> Result<()> {
        let _change = self.change();
        if self.is_link(path) { { let _g = self.names.lock().await; if !self.drop_link(path) { return err(Code::ENOENT, path); } } return self.save_links().await; }
        { let _g = self.names.lock().await; self.unlink_held(path).await?; }
        self.save_links().await
    }
    /// By whoever holds `names`.
    async fn unlink_held(&self, path: &str) -> Result<()> {
        if self.backend.stat(path).await?.kind == NodeKind::Dir { return err(Code::EISDIR, path); }
        if self.keep_for_others(path).await? { return Ok(()); }
        let node = self.node(path);
        if let Some(n) = &node { self.load(n).await?; }
        let _busy = match &node { Some(n) => Some(n.busy.lock().await), None => None };
        self.backend.remove(path).await?;
        if let Some(n) = &node { self.detach(n); }
        self.inos.borrow_mut().remove(path); self.drop_mode(path); self.drop_time(path); self.changed(path::dirname(path));
        Ok(())
    }
    fn detach(&self, n: &Node) {
        let mode = n.path().and_then(|p| self.mode_of(&p, n));
        let mut s = n.st.borrow_mut();
        s.last_mode = mode;
        if s.dirty { self.log(Rec::End { id: s.journal_id }); }
        if let Some(p) = s.path.take() { self.nodes.borrow_mut().remove(&p); }
        s.dirty = false;
        drop(s);
        self.notify();
    }
    /// Says when something was changed and when it was read. What is None stays.
    pub async fn set_times(&self, path: &str, mtime_ms: Option<f64>, read_ms: Option<f64>) -> Result<()> {
        let _change = self.change();
        let path = &*self.real(path);
        if self.is_link(path) && self.set_link_time(path, mtime_ms) { return self.save_links().await; }
        if let Some(n) = self.node(path) && n.st.borrow().dirty {
            let mut s = n.st.borrow_mut();
            let before = s.set_time.map_or(s.mtime_ms, |t| t.0);
            if let Some(m) = mtime_ms { s.set_time = Some((m, true)); } else { let m = s.set_time.map_or(s.mtime_ms, |t| t.0); s.set_time = Some((m, true)); }
            if read_ms.is_some() { s.read_ms = read_ms; } else if mtime_ms.is_some() && s.read_ms.is_none() { s.read_ms = Some(before); }
            return Ok(());
        }
        let basis = self.backend.stat(path).await?.mtime_ms;
        let was = self.stat(path).await?;
        self.put_time(path, Time { ms: mtime_ms.unwrap_or(was.mtime_ms), basis, read: read_ms.or(Some(was.atime_ms).filter(|a| *a != mtime_ms.unwrap_or(was.mtime_ms))), kept: true });
        self.schedule(self.options.flush_delay_ms);
        Ok(())
    }
    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let _change = self.change();
        { let _g = self.names.lock().await; self.rename_held(from, to).await?; }
        self.save_links().await
    }
    async fn rename_held(&self, from: &str, to: &str) -> Result<()> {
        if self.is_link(from) { return self.rename_link(from, to).await; }
        let unsaved = self.node(from).is_some_and(|n| n.st.borrow().dirty);
        let src = if unsaved { NodeKind::File } else { self.backend.stat(from).await?.kind };
        if from == to { return Ok(()); }
        if from == "/" || to == "/" { return err(Code::EBUSY, "/"); }
        if path::within(to, from) { return err(Code::EINVAL, "cannot move a directory into itself"); }
        if src != NodeKind::Dir { if self.real(to) == from { return Ok(()); } self.keep_for_others(to).await?; }
        if unsaved {
            self.move_file(from, to).await?;
            self.drop_link(to);
            self.changed(path::dirname(from)); self.changed(path::dirname(to));
            return Ok(());
        }
        if src == NodeKind::Dir && self.is_link(to) { return err(Code::ENOTDIR, to); }
        let dst = match self.backend.stat(to).await { Ok(s) => Some(s.kind), Err(e) if e.code == Code::ENOENT => None, Err(e) => return Err(e) };
        match (src, dst) {
            (NodeKind::File, Some(NodeKind::Dir)) => return err(Code::EISDIR, to),
            (NodeKind::Dir, Some(NodeKind::File)) => return err(Code::ENOTDIR, to),
            (NodeKind::Dir, Some(_)) if self.has_links(to) || !self.backend.list(to).await?.is_empty() => return err(Code::ENOTEMPTY, to),
            (NodeKind::Dir, d) => { self.move_tree(from.into(), to.into(), d.is_some()).await?; self.move_links(from, to); }
            _ => { self.move_file(from, to).await?; self.drop_link(to); }
        }
        self.changed(path::dirname(from)); self.changed(path::dirname(to));
        Ok(())
    }
    /// The browser cannot move directories, so files move one by one, several at a time. An interruption leaves each file in one place or the other.
    fn move_tree(&self, from: String, to: String, exists: bool) -> LocalBoxFuture<'_, Result<()>> {
        async move {
            if !exists { self.backend.mkdir(&to).await?; }
            let (dirs, files): (Vec<_>, Vec<_>) = self.backend.list(&from).await?.into_iter().map(|(name, kind)| (path::join(&from, &name), path::join(&to, &name), kind)).partition(|e| e.2 == NodeKind::Dir);
            // Those that have begun are finished even when one fails.
            let failed = RefCell::new(Ok(()));
            stream::iter(files).for_each_concurrent(COMMITS_AT_ONCE, |(a, b, _)| { let failed = &failed; async move {
                if failed.borrow().is_ok() && let Err(e) = self.move_file(&a, &b).await { *failed.borrow_mut() = Err(e); }
            } }).await;
            failed.into_inner()?;
            for (a, b, _) in dirs { self.move_tree(a, b, false).await?; }
            self.backend.remove(&from).await?;
            self.move_ino(&from, &to);
            if let Some(t) = self.drop_time(&from) { self.put_time(&to, t); }
            Ok(())
        }.boxed_local()
    }
    /// At every step the contents exist at the old path, at the new path, or in the journal.
    async fn move_file(&self, from: &str, to: &str) -> Result<()> {
        self.backend.may_write(to).await?;
        let (mut node, replaced) = (self.node(from), self.node(to));
        for n in [&node, &replaced].into_iter().flatten() { self.load(n).await?; }
        let (mut time, kept) = (None, self.times_kept(from));
        if !node.as_ref().is_some_and(|n| n.st.borrow().dirty) {
            let was = self.stat(from).await?;
            let open = node.clone();
            let _a = match &open { Some(n) => Some(n.busy.lock().await), None => None };
            let _b = match &replaced { Some(n) => Some(n.busy.lock().await), None => None };
            // What the folder already has safely is not taken from it, not even for a moment.
            let at_work = node.as_ref().is_some_and(|n| self.clock.now_ms() - n.st.borrow().changed_ms < AT_WORK_MS);
            let later = at_work && was.size <= MOVED_LATER_MAX && self.unsaved().bytes <= UNSAVED_MAX;
            // Chrome takes as long to move a file as to write it. Programs that write a file and then give it its name do not wait for that.
            let mut moved = if later && was.size <= AT_ONCE_MAX { false } else { self.backend.move_file(from, to).await? };
            if !moved && !later {
                let (s, blob) = self.backend.open(from).await?;
                let data = blob.read(0, s.size).await?;
                self.backend.write(to, &data).await?;
                self.backend.remove(from).await?;
                moved = true;
            }
            if moved {
                if let Some(r) = &replaced { self.detach(r); }
                let now = self.backend.stat(to).await?;
                if now.mtime_ms != was.mtime_ms { time = Some(Time { ms: was.mtime_ms, basis: now.mtime_ms, read: Some(was.atime_ms).filter(|a| *a != was.mtime_ms), kept }); }
                self.known(to, &now);
                if let Some(n) = &node { let base = Base::of(&now); let mut s = n.st.borrow_mut(); s.base = base; s.mtime_ms = now.mtime_ms; s.path = Some(to.into()); }
            } else {
                // Browsers take long to write some kinds of files. This one counts as changed, and is written with the others.
                let n = match node.take() { Some(n) => n, None => {
                    let (st, blob) = self.backend.open(from).await?;
                    let n = Rc::new(Node { ino: self.ino(from), st: RefCell::new(State { path: Some(from.into()), base: Base::of(&st), size: st.size, mtime_ms: st.mtime_ms, blob: Some(blob), ..State::default() }), busy: Mutex::new(()) });
                    self.nodes.borrow_mut().insert(from.into(), n.clone());
                    n
                } };
                self.load(&n).await?;
                self.touch(&n);
                { let mut s = n.st.borrow_mut(); s.set_time = Some((was.mtime_ms, kept)); s.read_ms = Some(was.atime_ms).filter(|a| *a != was.mtime_ms); }
                node = Some(n);
            }
        }
        if let Some(n) = node.as_ref().filter(|n| n.st.borrow().dirty) {
            let _a = n.busy.lock().await;
            let _b = match &replaced { Some(n) => Some(n.busy.lock().await), None => None };
            let made = self.backend.create_file(to).await?;
            self.known(to, &made);
            let base = Base::of(&made);
            if let Some(r) = &replaced { self.detach(r); }
            let only_copy = {
                let mut s = n.st.borrow_mut();
                let id = self.next_journal.replace(self.next_journal.get() + 1);
                self.log(Rec::Begin { id, path: to.into(), base });
                self.log(Rec::Truncate { id, size: 0 });
                self.log(Rec::Write { id, at: 0, data: s.data.clone().unwrap_or_default() });
                self.log(Rec::End { id: s.journal_id });
                let only_copy = s.base.holds_data();
                s.base = base; s.journal_id = id; s.path = Some(to.into()); s.generation += 1;
                // It may have been saved while we waited.
                s.dirty = true;
                only_copy
            };
            if only_copy { self.journal.settle().await; }
            self.backend.remove(from).await?;
            self.schedule(self.options.flush_delay_ms);
        }
        if let Some(n) = &node { let mut m = self.nodes.borrow_mut(); m.remove(from); m.insert(to.into(), n.clone()); }
        self.move_ino(from, to); self.renamed(from, to);
        self.drop_time(from);
        match time { Some(t) => self.put_time(to, t), None => { self.drop_time(to); } }
        Ok(())
    }

    // ---- Write-back ----

    pub fn unsaved(&self) -> Unsaved {
        let nodes = self.nodes.borrow();
        let dirty = || nodes.values().filter(|n| n.st.borrow().dirty);
        Unsaved { files: dirty().count(), bytes: dirty().map(|n| n.size()).sum(), blocked: self.blocked.borrow().clone() }
    }
    /// At once, but not more often than every `TELLING_MS`: counting takes longer than what a program does to one of many files.
    fn notify(&self) {
        if self.options.on_unsaved.is_none() || self.telling.get() { return; }
        self.tell();
        self.telling.set(true);
        let me = self.me.clone();
        self.clock.after(TELLING_MS, async move { if let Some(me) = me.upgrade() { me.telling.set(false); me.tell(); } }.boxed_local());
    }
    fn tell(&self) {
        let now = self.unsaved();
        if let Some(f) = &self.options.on_unsaved && self.told.borrow().as_ref() != Some(&now) { f(now.clone()); *self.told.borrow_mut() = Some(now); }
    }
    fn schedule(&self, delay: f64) {
        let now = self.clock.now_ms();
        if self.waiting.get().is_none() { self.waiting.set(Some(now)); }
        let at = now + delay;
        let (id, due) = self.timer.get();
        if due <= at { return; }
        self.timer.set((id + 1, at));
        let me = self.me.clone();
        self.clock.after(delay, async move {
            let Some(me) = me.upgrade() else { return };
            // Superseded by an earlier deadline.
            if me.timer.get().0 != id + 1 { return; }
            me.timer.set((id + 1, f64::INFINITY));
            let (now, pause) = (me.clock.now_ms(), me.options.flush_delay_ms);
            let patient = me.waiting.get().is_some_and(|since| now - since < pause * PATIENCE);
            if patient && now - me.last_change.get() < pause && me.unsaved().bytes < WAITING_MAX { return me.schedule(pause); }
            me.sync().await.ok(); // failures are reported through `blocked`
        }.boxed_local());
        self.notify();
    }
    /// Commits one file now. Used by fsync.
    pub async fn sync_node(&self, node: &Node) -> Result<()> { let _busy = node.busy.lock().await; self.commit(node).await }
    /// Commits every unsaved file. What cannot be saved stays in memory and in the journal, and the first error is returned.
    pub async fn sync(&self) -> Result<()> {
        let _g = self.syncing.lock().await;
        self.waiting.set(None);
        let links = self.save_links().await;
        let dirty: Vec<_> = self.nodes.borrow().values().filter(|n| n.st.borrow().dirty).cloned().collect();
        let failed = RefCell::new(None);
        let (small, large): (Vec<_>, Vec<_>) = dirty.into_iter().partition(|n| n.size() <= SMALL_MAX);
        let busy = self.clock.now_ms() - self.last_change.get() < self.options.flush_delay_ms;
        for (files, at_once) in [(small, if busy { SMALL_MEANWHILE } else { SMALL_AT_ONCE }), (large, COMMITS_AT_ONCE)] {
            stream::iter(files).for_each_concurrent(at_once, |n| { let failed = &failed; async move {
                // Without permission or space, no other file can be saved either. The browser may also refuse a single file.
                if failed.borrow().as_ref().is_some_and(of_folder) { return; }
                if let Err(e) = self.sync_node(&n).await { failed.borrow_mut().get_or_insert(e); }
            } }).await;
        }
        let failed = failed.into_inner().or(links.err()).or(self.store_times().await.err());
        *self.blocked.borrow_mut() = failed.as_ref().map(|e| e.to_string());
        self.shorten();
        self.evict(); self.notify();
        failed.map_or(Ok(()), Err)
    }
    /// The journal without what is saved by now. While something stays unsaved, only once that is most of a long journal.
    fn shorten(&self) {
        let left = self.unsaved();
        if left.files > 0 && (self.logged.get() < JOURNAL_MAX || left.bytes > self.logged.get() / 4) { return; }
        let nodes = self.nodes.borrow();
        let dirty: Vec<_> = nodes.values().filter(|n| n.st.borrow().dirty).collect();
        if dirty.iter().any(|n| n.st.borrow().data.is_none()) { return; }
        self.journal.reset(); self.logged.set(0);
        for n in dirty {
            let s = n.st.borrow();
            let (Some(path), Some(data)) = (s.path.clone(), s.data.clone()) else { continue };
            self.log(Rec::Begin { id: s.journal_id, path, base: s.base });
            self.log(Rec::Truncate { id: s.journal_id, size: 0 });
            self.log(Rec::Write { id: s.journal_id, at: 0, data });
        }
    }
    async fn commit(&self, node: &Node) -> Result<()> {
        self.load(node).await?;
        let (path, generation, data, base, id) = { let s = node.st.borrow(); match &s.path { Some(p) if s.dirty => (p.clone(), s.generation, s.data.clone().unwrap_or_default(), s.base, s.journal_id), _ => return Ok(()) } };
        match self.backend.open(&path).await {
            Ok((d, theirs)) if !base.matches(&d) => { self.keep_copy(&path, &theirs.read(0, d.size).await?).await?; }
            Err(e) if e.code != Code::ENOENT => return Err(e),
            _ => {}
        }
        self.log(Rec::Prepare { id, crc: crc32(&[&data]), size: data.len() as u64 });
        let st = self.backend.write(&path, &data).await?;
        self.known(&path, &st);
        let mut s = node.st.borrow_mut();
        s.base = Base::of(&st);
        // Programs like make compare times, so a file is as old as its contents, not as its place on disk.
        if s.generation == generation { let (ms, kept) = s.set_time.unwrap_or((s.mtime_ms, false)); self.put_time(&path, Time { ms, basis: st.mtime_ms, read: s.read_ms, kept: kept || s.read_ms.is_some() }); }
        if s.generation == generation { s.dirty = false; s.mtime_ms = st.mtime_ms; self.log(Rec::End { id }); } else { drop(s); self.schedule(self.options.flush_delay_ms); }
        Ok(())
    }
}
/// Whether nothing at all can be saved to the folder, and not only one file.
fn of_folder(e: &Error) -> bool { matches!(e.code, Code::EACCES | Code::ENOSPC) }
fn resize(d: &mut Vec<u8>, size: u64) -> Result<()> {
    let size = usize::try_from(size).ok().filter(|s| *s < 1 << 31).ok_or_else(|| Error::new(Code::EFBIG, "a file being written must fit in memory"))?;
    if size > d.len() { d.try_reserve(size - d.len()).map_err(|_| Error::from(Code::ENOMEM))?; }
    d.resize(size, 0);
    Ok(())
}
