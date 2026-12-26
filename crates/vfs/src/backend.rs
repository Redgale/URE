use crate::path::{basename, dirname};
use async_trait::async_trait;
use std::{cell::{Cell, RefCell}, collections::BTreeMap, rc::Rc};
use usi::{Changes, Code, Error, NodeKind, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackendStat { pub kind: NodeKind, pub size: u64, pub mtime_ms: f64 }

/// A snapshot of a file's committed contents, readable in parts.
#[async_trait(?Send)]
pub trait Blob { async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>>; }

/// What somebody did to a file or folder in storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside { Modified, Appeared, Gone }
pub type Heard = Box<dyn Fn(&str, Outside)>;
/// Durable storage under the VFS. Paths are normalised.
#[async_trait(?Send)]
pub trait Backend {
    async fn stat(&self, path: &str) -> Result<BackendStat>;
    async fn list(&self, path: &str) -> Result<Vec<(String, NodeKind)>>;
    /// Like `stat` and `list`, but may tell how it was a moment ago. For programs that look around; whatever replaces or removes something
    /// has to ask the others.
    async fn glance(&self, path: &str) -> Result<BackendStat> { self.stat(path).await }
    async fn glance_list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> { self.list(path).await }
    /// To read a file. When it has changed since, reading from the blob fails, and `open` gives a new one.
    async fn glance_open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.open(path).await }
    /// A file's state and contents as of one moment. Fails with EISDIR for a directory.
    async fn open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)>;
    /// Creates an empty file, or leaves an existing one alone.
    async fn create_file(&self, path: &str) -> Result<BackendStat>;
    /// Replaces the whole file. Readers see the old or the new contents, never a mixture.
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat>;
    /// Fails if the file is there but may not be replaced. `write` would only tell when a program has long gone on.
    async fn may_write(&self, path: &str) -> Result<()>;
    async fn mkdir(&self, path: &str) -> Result<()>;
    /// Removes a file or an empty directory.
    async fn remove(&self, path: &str) -> Result<()>;
    /// Something here was changed by another hand: what was remembered of it is no longer true.
    fn changed_outside(&self, _path: &str) {}
    /// Whether somebody is still putting this file in place, so that whoever opens it would wait.
    fn on_its_way(&self, _path: &str) -> bool { false }
    /// Counts what others changed here, as far as it was heard of. None while nobody would tell.
    fn changes(&self) -> Option<Changes> { None }
    /// Calls this for changes, as far as storage hears of them. Some of them are URE's own.
    fn on_outside(&self, _heard: Heard) {}
    /// Moves a file without copying, replacing the target. Returns false, with nothing changed, when that is not possible.
    async fn move_file(&self, from: &str, to: &str) -> Result<bool>;
}

enum Entry { File(Rc<Vec<u8>>, f64), Dir }
/// Ephemeral storage: tests, and trying URE without choosing a folder.
#[derive(Default)]
pub struct MemoryBackend { files: RefCell<BTreeMap<String, Entry>>, ticks: Cell<u32>, /** As if others could change it unnoticed. */ pub unwatched: Cell<bool>, /** As if others had changed so much. */ pub others: Cell<Changes>, heard: RefCell<Option<Heard>> }
struct MemoryBlob(Rc<Vec<u8>>);
#[async_trait(?Send)]
impl Blob for MemoryBlob { async fn read(&self, s: u64, e: u64) -> Result<Vec<u8>> { let n = self.0.len() as u64; Ok(self.0[s.min(n) as usize..e.min(n) as usize].to_vec()) } }

impl MemoryBackend {
    /// As if the browser reported this.
    pub fn say(&self, path: &str, what: Outside) { if let Some(f) = &*self.heard.borrow() { f(path, what); } }
    fn kind(&self, path: &str) -> Result<NodeKind> {
        if path == "/" { return Ok(NodeKind::Dir); }
        match self.files.borrow().get(path) { Some(Entry::Dir) => return Ok(NodeKind::Dir), Some(_) => return Ok(NodeKind::File), None => {} }
        Err(Error::new(if self.kind(dirname(path))? == NodeKind::File { Code::ENOTDIR } else { Code::ENOENT }, path))
    }
    fn parent(&self, path: &str) -> Result<()> { if self.kind(dirname(path))? == NodeKind::Dir { Ok(()) } else { Err(Error::new(Code::ENOTDIR, path)) } }
    /// Strictly increasing, so two writes never look alike.
    fn tick(&self) -> f64 { self.ticks.set(self.ticks.get() + 1); 1.7e12 + self.ticks.get() as f64 }
    fn children(&self, path: &str) -> Vec<(String, NodeKind)> {
        self.files.borrow().iter().filter(|(p, _)| dirname(p) == path).map(|(p, e)| (basename(p).into(), if matches!(e, Entry::Dir) { NodeKind::Dir } else { NodeKind::File })).collect()
    }
}
#[async_trait(?Send)]
impl Backend for MemoryBackend {
    async fn may_write(&self, _: &str) -> Result<()> { Ok(()) }
    fn on_outside(&self, heard: Heard) { *self.heard.borrow_mut() = Some(heard); }
    fn changes(&self) -> Option<Changes> { (!self.unwatched.get()).then(|| self.others.get()) }
    async fn stat(&self, path: &str) -> Result<BackendStat> {
        let kind = self.kind(path)?;
        Ok(match self.files.borrow().get(path) { Some(Entry::File(d, t)) => BackendStat { kind, size: d.len() as u64, mtime_ms: *t }, _ => BackendStat { kind, size: 0, mtime_ms: 0.0 } })
    }
    async fn list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> { if self.kind(path)? == NodeKind::File { return Err(Error::new(Code::ENOTDIR, path)); } Ok(self.children(path)) }
    async fn open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { let kind = self.kind(path)?; match self.files.borrow().get(path) { Some(Entry::File(d, t)) => Ok((BackendStat { kind, size: d.len() as u64, mtime_ms: *t }, Rc::new(MemoryBlob(d.clone())))), _ => Err(Error::new(Code::EISDIR, path)) } }
    async fn create_file(&self, path: &str) -> Result<BackendStat> {
        match self.kind(path) { Ok(NodeKind::Dir) => return Err(Error::new(Code::EISDIR, path)), Ok(_) => {} Err(e) if e.code == Code::ENOENT => { self.write(path, &[]).await?; } Err(e) => return Err(e) }
        self.stat(path).await
    }
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat> { self.parent(path)?; let t = self.tick(); self.files.borrow_mut().insert(path.into(), Entry::File(Rc::new(data.to_vec()), t)); self.stat(path).await }
    async fn mkdir(&self, path: &str) -> Result<()> { if self.kind(path).is_ok() { return Err(Error::new(Code::EEXIST, path)); } self.parent(path)?; self.files.borrow_mut().insert(path.into(), Entry::Dir); Ok(()) }
    async fn remove(&self, path: &str) -> Result<()> { self.kind(path)?; if !self.children(path).is_empty() { return Err(Error::new(Code::ENOTEMPTY, path)); } self.files.borrow_mut().remove(path); Ok(()) }
    async fn move_file(&self, from: &str, to: &str) -> Result<bool> { self.parent(to)?; self.kind(from)?; let mut f = self.files.borrow_mut(); if let Some(e) = f.remove(from) { f.insert(to.into(), e); } Ok(true) }
}
