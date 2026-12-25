//! A folder together with URE's system files, which are in the page, and the programs, which lie in few files: they show wherever the
//! folder has nothing of that name (ADR 0062).
//! What is written goes into the folder. Of what is removed there is a note, so that the one below does not come through.
use crate::{builtin::{EARLY, Index, piece_file, record_path, removed_file}, path, root::{mkdirp, write_paths}, wait::Waiters};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet, HashMap}, rc::Rc};
use usi::{Code, Error, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob};

/// The contents of all programs, one behind the other.
#[async_trait::async_trait(?Send)]
pub trait Source {
    /// Whether these bytes have arrived.
    fn ready(&self, start: u64, end: u64) -> bool;
    /// Waits for them.
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>>;
}
/// As `builtin::store` has put them into the folder.
pub struct Stored { b: Rc<dyn Backend>, id: String, size: u64, piece: u64, /** Those that were needed so far. */ open: RefCell<HashMap<u64, Rc<dyn Blob>>> }
impl Stored { pub fn new(b: Rc<dyn Backend>, index: &Index) -> Stored { Stored { b, id: index.id.clone(), size: index.size(), piece: index.piece, open: RefCell::default() } } }
#[async_trait::async_trait(?Send)]
impl Source for Stored {
    fn ready(&self, _: u64, _: u64) -> bool { true }
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut at = start;
        while at < end {
            let n = at / self.piece;
            let (from, to) = (at - n * self.piece, (end - n * self.piece).min(self.piece));
            let known = self.open.borrow().get(&n).cloned();
            let file = match known { Some(f) => f, None => {
                let path = piece_file(&self.id, n);
                let (s, f) = self.b.open(&path).await?;
                if s.size != self.piece.min(self.size - n * self.piece) { return Err(Error::new(Code::EIO, format!("{path} is damaged"))); }
                self.open.borrow_mut().insert(n, f.clone());
                f
            } };
            let part = file.read(from, to).await?;
            if at == start && to + n * self.piece == end { return Ok(part); }
            out.extend(part);
            at = n * self.piece + to;
        }
        Ok(out)
    }
}
/// They arrive in pieces, in any order.
pub struct Pieces { sizes: Vec<u64>, here: RefCell<Vec<Option<Rc<dyn Blob>>>>, /** Nothing more comes. */ over: Cell<bool>, changed: Waiters }
impl Pieces {
    pub fn new(sizes: Vec<u64>) -> Pieces { Pieces { here: RefCell::new(vec![None; sizes.len()]), sizes, over: Cell::default(), changed: Waiters::default() } }
    pub fn put(&self, n: usize, piece: Rc<dyn Blob>) { if let Some(p) = self.here.borrow_mut().get_mut(n) { *p = Some(piece); } self.changed.wake(); }
    /// Whoever waits for a piece that is missing hears that it never comes.
    pub fn over(&self) { self.over.set(true); self.changed.wake(); }
    /// Which pieces these bytes still need.
    pub fn missing(&self, start: u64, end: u64) -> Vec<usize> { let here = self.here.borrow(); self.parts(start, end).map(|p| p.0).filter(|n| here[*n].is_none()).collect() }
    /// The pieces that these bytes lie in, each with the bytes in it.
    fn parts(&self, start: u64, end: u64) -> impl Iterator<Item = (usize, u64, u64)> {
        self.sizes.iter().scan(0, |at, n| { let from = *at; *at += n; Some((from, *n)) }).enumerate().filter(move |(_, (from, n))| start < from + n && end > *from).map(move |(i, (from, n))| (i, start.max(from) - from, end.min(from + n) - from))
    }
}
#[async_trait::async_trait(?Send)]
impl Source for Pieces {
    fn ready(&self, start: u64, end: u64) -> bool { let here = self.here.borrow(); self.parts(start, end).all(|p| here[p.0].is_some()) }
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        let mut out = vec![];
        for (n, from, to) in self.parts(start, end) {
            let piece = self.changed.until(|| match &self.here.borrow()[n] { Some(p) => Some(Ok(p.clone())), None => self.over.get().then(|| Err(Error::new(Code::EIO, "the built-in programs did not arrive"))) }).await?;
            out.extend(piece.read(from, to).await?);
        }
        Ok(out)
    }
}
#[derive(Clone)]
enum Data { At(u64, u64), /** Made here. */ Made(Rc<Vec<u8>>) }
impl Data { fn len(&self) -> u64 { match self { Data::At(_, n) => *n, Data::Made(d) => d.len() as u64 } } }
/// What the programs consist of, as folders and files.
struct Lower { files: HashMap<String, Data>, dirs: BTreeMap<String, Vec<(String, NodeKind)>>, mtime_ms: f64, from: Rc<dyn Source> }
struct Part { from: Rc<dyn Source>, data: Data }
#[async_trait::async_trait(?Send)]
impl Blob for Part {
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        let n = self.data.len();
        let (start, end) = (start.min(n), end.min(n));
        if start >= end { return Ok(vec![]); }
        match &self.data { Data::At(at, _) => self.from.read(at + start, at + end).await, Data::Made(d) => Ok(d[start as usize..end as usize].to_vec()) }
    }
}
type Listing = Vec<(String, NodeKind)>;

/// The files of URE itself, or the programs that come with it.
#[derive(Default)]
struct Layer { lower: RefCell<Option<Rc<Lower>>>, removed: RefCell<BTreeSet<String>>, /** There is a note to save. */ unsaved: Cell<bool>, /** Something was removed since it shows. */ touched: Cell<bool> }
impl Layer {
    fn get(&self) -> Option<Rc<Lower>> { self.lower.borrow().clone() }
    fn set(&self, l: Lower, removed: BTreeSet<String>) { *self.lower.borrow_mut() = Some(Rc::new(l)); *self.removed.borrow_mut() = removed; self.touched.set(false); }
}

pub struct Packed {
    real: Rc<dyn Backend>, system: Layer, programs: Layer,
    /** Files of the folder that are about to give way. Whoever wants them waits. */ busy: RefCell<BTreeSet<String>>, changed: Waiters,
    /** Which programs these are. */ id: RefCell<String>, /** The folder does not have all of them yet. */ early: Cell<bool>, listener: RefCell<Option<Box<dyn Fn()>>>,
}
impl Packed {
    pub fn new(real: Rc<dyn Backend>) -> Packed { Packed { real, system: Layer::default(), programs: Layer::default(), busy: RefCell::default(), changed: Waiters::default(), id: RefCell::default(), early: Cell::default(), listener: RefCell::default() } }
    /// From now on these system files show, without what was `removed`. To be called before anything is asked for.
    pub fn show_system(&self, files: Vec<(String, Vec<u8>)>, mtime_ms: f64, removed: BTreeSet<String>) {
        let mut l = Lower { files: HashMap::new(), dirs: BTreeMap::new(), mtime_ms, from: Rc::new(Pieces::new(vec![])) };
        for (p, d) in files { l.add(p, Data::Made(Rc::new(d))); }
        self.system.set(l, removed);
    }
    /// From now on these programs show, without what was `removed`.
    pub fn show(&self, index: &Index, from: Rc<dyn Source>, removed: BTreeSet<String>) {
        let mut l = Lower { files: HashMap::new(), dirs: BTreeMap::new(), mtime_ms: index.mtime_ms, from };
        for (manifest, files) in &index.packages {
            let Ok(record) = crate::builtin::record(manifest) else { continue };
            l.add(record_path(&record.0), Data::Made(Rc::new(record.1)));
            for (p, at, n) in files { l.add(p.clone(), Data::At(*at, *n)); }
        }
        let tops: Vec<String> = l.dirs.get("/").into_iter().flatten().map(|(n, _)| format!("/{n}")).collect();
        self.programs.set(l, removed); self.id.replace(index.id.clone()); self.early.set(false);
        for t in tops { self.real.changed_outside(&t); }
        self.changed.wake();
    }
    /// The same contents, from another place.
    pub fn moved(&self, from: Rc<dyn Source>) { let mut l = self.programs.lower.borrow_mut(); if let Some(old) = l.take() { *l = Some(Rc::new(Lower { files: old.files.clone(), dirs: old.dirs.clone(), mtime_ms: old.mtime_ms, from })); } }
    /// The folder is about to get the programs, and these files give way to them.
    pub fn busy(&self, files: &BTreeSet<String>) { self.early.set(true); self.busy.borrow_mut().extend(files.iter().cloned()); }
    pub fn here(&self, path: &str) { self.real.changed_outside(path); self.busy.borrow_mut().remove(path); self.changed.wake(); }
    /// Nothing more gives way, whether or not everything did. `whole` if the folder has the programs now.
    pub fn settled(&self, whole: bool) {
        for p in std::mem::take(&mut *self.busy.borrow_mut()) { self.real.changed_outside(&p); }
        self.changed.wake();
        // What was removed meanwhile is noted elsewhere from now on.
        if whole { self.early.set(false); if self.programs.touched.get() { self.note(&self.programs); } }
    }
    /// Calls this when there are notes to `save`, once until that is done.
    pub fn on_change(&self, f: Box<dyn Fn()>) { *self.listener.borrow_mut() = Some(f); }
    pub async fn save(&self) -> Result<()> {
        if self.system.unsaved.replace(false) {
            let removed = self.system.removed.borrow().clone();
            if let Err(e) = write_paths(&*self.real, crate::root::REMOVED, &removed).await { self.system.unsaved.set(true); return Err(e); }
        }
        if self.programs.unsaved.replace(false) {
            let removed = self.programs.removed.borrow().clone();
            let (early, list) = (self.early.get(), removed_file(&self.id.borrow()));
            if let Err(e) = write_paths(&*self.real, if early { EARLY } else { &list }, &removed).await { self.programs.unsaved.set(true); return Err(e); }
            if !early { self.real.remove(EARLY).await.ok(); }
        }
        Ok(())
    }
    fn note(&self, l: &Layer) { let known = self.system.unsaved.get() || self.programs.unsaved.get(); l.unsaved.set(true); if !known && let Some(f) = &*self.listener.borrow() { f(); } }

    async fn whole(&self, path: &str) { self.changed.until(|| (!self.busy.borrow().contains(path)).then_some(())).await }
    /// A file of the system or a program, or a folder of them (None), if nobody has removed it.
    fn below(&self, path: &str) -> Option<(Rc<Lower>, Option<Data>)> {
        let mut dir = None;
        for layer in [&self.system, &self.programs] {
            let Some(l) = layer.get() else { continue };
            let data = l.files.get(path).cloned();
            if data.is_none() && !l.dirs.contains_key(path) || layer.removed.borrow().contains(path) { continue; }
            if data.is_some() { return Some((l, data)); }
            dir = Some((l, None));
        }
        dir
    }
    fn stat_below(&self, path: &str) -> Option<BackendStat> { self.below(path).map(|(l, d)| d.map_or(BackendStat { kind: NodeKind::Dir, size: 0, mtime_ms: 0.0 }, |d| BackendStat { kind: NodeKind::File, size: d.len(), mtime_ms: l.mtime_ms })) }
    /// Whether the folder itself may have something here. That takes no question to the browser, if it is known what is in the folders above.
    async fn may_have(&self, path: &str) -> bool {
        let mut at = "/".to_string();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            match self.real.glance_list(&at).await { Ok(l) if !l.iter().any(|(n, _)| n == part) => return false, Err(e) if e.code == Code::ENOENT => return false, _ => {} }
            at = path::join(&at, part);
        }
        true
    }
    /// What is missing in the folder: below, or nowhere.
    fn missing<T>(&self, path: &str, e: Error) -> Result<T> {
        let mut up = path;
        while up != "/" { up = path::dirname(up); if let Some((_, d)) = self.below(up) { if d.is_some() { return Err(Error::new(Code::ENOTDIR, path)); } break; } }
        Err(e)
    }
    async fn state(&self, path: &str, glance: bool) -> Result<BackendStat> {
        self.whole(path).await;
        let below = self.stat_below(path);
        // The folder of both is one that is there. The file below is covered by one of the folder.
        if let Some(s) = &below && (s.kind == NodeKind::Dir || glance && !self.may_have(path).await) { return Ok(*s); }
        match if glance { self.real.glance(path).await } else { self.real.stat(path).await } {
            Err(e) if matches!(e.code, Code::ENOENT | Code::ENOTDIR) => match below { Some(s) => Ok(s), None => self.missing(path, e) },
            r => r,
        }
    }
    async fn listing(&self, path: &str, glance: bool) -> Result<Listing> {
        let below = self.below(path);
        let r = if below.is_some() && !self.may_have(path).await { Err(Error::new(Code::ENOENT, path)) } else if glance { self.real.glance_list(path).await } else { self.real.list(path).await };
        let mut l = match (r, &below) {
            (Err(e), Some((_, None))) if e.code == Code::ENOENT => vec![],
            (Err(e), Some((_, Some(_)))) if e.code == Code::ENOENT => return Err(Error::new(Code::ENOTDIR, path)),
            (Err(e), None) if e.code == Code::ENOENT => return self.missing(path, e),
            (r, _) => r?,
        };
        if let Some((_, None)) = below {
            let mut known: BTreeSet<String> = l.iter().map(|e| e.0.clone()).collect();
            for layer in [&self.system, &self.programs] {
                let (Some(lower), removed) = (layer.get(), layer.removed.borrow()) else { continue };
                for (n, kind) in lower.dirs.get(path).into_iter().flatten() { if (removed.is_empty() || !removed.contains(&path::join(path, n))) && known.insert(n.clone()) { l.push((n.clone(), *kind)); } }
            }
        }
        Ok(l)
    }
    async fn file(&self, path: &str, glance: bool) -> Result<(BackendStat, Rc<dyn Blob>)> {
        self.whole(path).await;
        let below = self.below(path);
        if matches!(below, Some((_, None))) { return Err(Error::new(Code::EISDIR, path)); }
        let r = if below.is_some() && !self.may_have(path).await { Err(Error::new(Code::ENOENT, path)) } else if glance { self.real.glance_open(path).await } else { self.real.open(path).await };
        match (r, below) {
            (Err(e), Some((l, Some(data)))) if matches!(e.code, Code::ENOENT | Code::ENOTDIR) => Ok((BackendStat { kind: NodeKind::File, size: data.len(), mtime_ms: l.mtime_ms }, Rc::new(Part { from: l.from.clone(), data }))),
            (Err(e), None) if e.code == Code::ENOENT => self.missing(path, e),
            (r, _) => r,
        }
    }
    /// Before something is written: the folder around it may be one of the programs' only.
    async fn around(&self, path: &str) -> Result<()> {
        let d = path::dirname(path);
        match self.below(d) { Some((_, None)) if !self.may_have(d).await => mkdirp(&*self.real, d).await, Some((_, Some(_))) if !self.may_have(d).await => Err(Error::new(Code::ENOTDIR, path)), _ => Ok(()) }
    }
    fn hide(&self, path: &str) {
        for layer in [&self.system, &self.programs] { if layer.get().is_some_and(|l| l.files.contains_key(path) || l.dirs.contains_key(path)) && layer.removed.borrow_mut().insert(path.into()) { layer.touched.set(true); self.note(layer); } }
    }
}
impl Lower {
    fn add(&mut self, path: String, data: Data) {
        let (mut at, mut kind) = (path.clone(), NodeKind::File);
        while at != "/" {
            let (up, name) = (path::dirname(&at).to_string(), path::basename(&at).to_string());
            let known = self.dirs.contains_key(&up);
            self.dirs.entry(up.clone()).or_default().push((name, kind));
            if known { break; }
            (at, kind) = (up, NodeKind::Dir);
        }
        self.files.insert(path, data);
    }
}
#[async_trait::async_trait(?Send)]
impl Backend for Packed {
    async fn may_write(&self, path: &str) -> Result<()> { self.whole(path).await; if self.below(path).is_some() && !self.may_have(path).await { return Ok(()); } self.real.may_write(path).await }
    async fn stat(&self, path: &str) -> Result<BackendStat> { self.state(path, false).await }
    async fn glance(&self, path: &str) -> Result<BackendStat> { self.state(path, true).await }
    async fn list(&self, path: &str) -> Result<Listing> { self.listing(path, false).await }
    async fn glance_list(&self, path: &str) -> Result<Listing> { self.listing(path, true).await }
    async fn open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.file(path, false).await }
    async fn glance_open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.file(path, true).await }
    async fn create_file(&self, path: &str) -> Result<BackendStat> {
        self.whole(path).await;
        if let Some(s) = self.stat_below(path) && !self.may_have(path).await { return if s.kind == NodeKind::Dir { Err(Error::new(Code::EISDIR, path)) } else { Ok(s) }; }
        self.around(path).await?;
        self.real.create_file(path).await
    }
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat> {
        self.whole(path).await;
        if matches!(self.below(path), Some((_, None))) { return Err(Error::new(Code::EISDIR, path)); }
        self.around(path).await?;
        self.real.write(path, data).await
    }
    async fn mkdir(&self, path: &str) -> Result<()> {
        if self.below(path).is_some() { return Err(Error::new(Code::EEXIST, path)); }
        self.around(path).await?;
        self.real.mkdir(path).await
    }
    async fn remove(&self, path: &str) -> Result<()> {
        self.whole(path).await;
        let below = self.below(path);
        if below.is_some() {
            if matches!(below, Some((_, None))) && !self.listing(path, false).await?.is_empty() { return Err(Error::new(Code::ENOTEMPTY, path)); }
            if self.may_have(path).await { match self.real.remove(path).await { Err(e) if e.code == Code::ENOENT => {} r => r? } }
            self.hide(path);
            return Ok(());
        }
        self.real.remove(path).await
    }
    fn on_outside(&self, heard: vfs::Heard) { self.real.on_outside(heard); }
    fn changed_outside(&self, path: &str) { self.real.changed_outside(path); }
    fn on_its_way(&self, path: &str) -> bool { self.busy.borrow().contains(path) || matches!(self.below(path), Some((l, Some(Data::At(at, n)))) if !l.from.ready(at, at + n)) }
    fn changes(&self) -> Option<usi::Changes> { self.real.changes() }
    async fn move_file(&self, from: &str, to: &str) -> Result<bool> {
        self.whole(from).await; self.whole(to).await;
        if self.below(from).is_some() && !self.may_have(from).await { return Ok(false); }
        self.around(to).await?;
        let moved = self.real.move_file(from, to).await?;
        if moved { self.hide(from); }
        Ok(moved)
    }
}
