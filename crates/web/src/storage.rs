//! Storage behind a directory handle: the user's folder, or the browser's private file system.
use crate::js::{self, DirHandle, FileHandle, SyncFile, Writable};
use async_trait::async_trait;
use js_sys::{Array, Uint8Array};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};
use usi::{Code, Error, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob, names::{on_disk, otherwise, shown}, path::{basename, dirname}};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

struct FileBlob(web_sys::File, String);
#[async_trait(?Send)]
impl Blob for FileBlob {
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        if start >= end { return Ok(vec![]); }
        let part = self.0.slice_with_f64_and_f64(start as f64, end as f64).map_err(js::io_error)?;
        // The browser refuses when the file changed on disk after we looked at it.
        let buf = JsFuture::from(part.array_buffer()).await.map_err(|e| Error::new(Code::EIO, format!("{} changed while being read ({})", self.1, js::describe(&e))))?;
        Ok(Uint8Array::new(&buf).to_vec())
    }
}

pub struct HandleBackend {
    /// Writes files in place instead of replacing them in one step. Only the browser's own storage can do this, only in a worker, and
    /// in Firefox it is many times faster. For files that can simply be written again after an interruption.
    pub in_place: bool,
    root: DirHandle, dirs: RefCell<HashMap<String, DirHandle>>, seen: RefCell<HashMap<String, f64>>,
    /// What folders contained a moment ago, and how often that has changed.
    lists: RefCell<HashMap<String, (f64, Vec<(String, NodeKind)>)>>, changes: Cell<u32>, /** Files that were looked at a moment ago. */ stats: RefCell<HashMap<String, (f64, BackendStat)>>, /** When all directory handles were last thrown away. */ renewed: Cell<f64> }
/// How long a directory that was just seen is believed to still exist. Programs look at the directories above a file
/// again and again, and every look is a round trip to the browser.
const BELIEVED_MS: f64 = 1000.0;
/// Endings Chrome moves without a question. For those it thinks of as dangerous (`.py`, `.sh`, `.desktop` and many more) it wants to
/// ask the person, and where it cannot, `move()` never answers. Everything that is not listed here is copied and then removed.
const MOVABLE: &str = "txt md c h cc cpp cxx hpp hh hxx o a d tmp s i inc in rs rlib rmeta toml lock json css csv tsv log conf cfg ini yml yaml xml mk cmake wasm urepkg trashinfo db sqlite sqlite3 png jpg jpeg gif webp bmp ico mp3 ogg wav flac mp4 webm zip gz tar bz2 xz 7z zst pdf bin dat iso";
fn movable(path: &str) -> bool { match basename(path).rsplit_once('.') { None => true, Some((_, end)) => MOVABLE.split(' ').any(|m| m.eq_ignore_ascii_case(end)) } }
fn stat_of(f: &web_sys::File) -> BackendStat { BackendStat { kind: NodeKind::File, size: f.size() as u64, mtime_ms: f.last_modified() } }
const DIR: BackendStat = BackendStat { kind: NodeKind::Dir, size: 0, mtime_ms: 0.0 };
/// Gives the browser `name` as URE stores it, and if the browser refuses that name, its second form (`vfs::names::otherwise`):
/// Chrome refuses more names on some systems than URE knows of, such as `mypy.ini` on Windows.
async fn named<T, F: std::future::Future<Output = std::result::Result<T, JsValue>>>(name: &str, call: impl Fn(String) -> F) -> std::result::Result<T, JsValue> {
    match call(on_disk(name)).await { Err(e) if js::get(&e, "name").as_string().as_deref() == Some("TypeError") => call(otherwise(name)).await, r => r }
}

/// `mismatch` is what finding the other kind of entry means for this operation.
fn translate(e: JsValue, path: &str, mismatch: Code) -> Error {
    match js::get(&e, "name").as_string().unwrap_or_default().as_str() {
        "NotFoundError" => Error::new(Code::ENOENT, path),
        "TypeMismatchError" => Error::new(mismatch, path),
        "NotAllowedError" | "SecurityError" => Error::new(Code::EACCES, "the browser no longer has permission to use this folder"),
        "QuotaExceededError" => Error::new(Code::ENOSPC, path),
        "NoModificationAllowedError" => Error::new(Code::EBUSY, format!("{path} is in use by another program or tab")),
        "InvalidModificationError" => Error::new(Code::ENOTEMPTY, path),
        "TypeError" => Error::new(Code::EINVAL, format!("the browser does not allow the name {:?}", basename(path))),
        _ => Error::new(Code::EIO, format!("{path} ({})", js::describe(&e))),
    }
}
impl HandleBackend {
    pub fn new(root: DirHandle) -> Self {
        HandleBackend { in_place: false, root, dirs: RefCell::default(), seen: RefCell::default(), lists: RefCell::default(), changes: Cell::default(), stats: RefCell::default(), renewed: Cell::default() }
    }
    /// An entry of a folder may have appeared or gone. To be called after that, so that no listing from before is kept.
    fn changed(&self, path: &str) { self.changes.set(self.changes.get().wrapping_add(1)); self.lists.borrow_mut().remove(dirname(path)); self.stats.borrow_mut().remove(path); }
    /// Remembers how we left a file.
    fn known(&self, path: &str, s: BackendStat) -> BackendStat {
        let (now, mut all) = (js_sys::Date::now(), self.stats.borrow_mut());
        if all.len() > 10_000 { all.retain(|_, (t, _)| now - *t < BELIEVED_MS); }
        all.insert(path.into(), (now, s));
        s
    }
    async fn dir(&self, path: &str) -> Result<DirHandle> {
        let mut at = self.root.clone();
        let mut p = String::new();
        for part in path.split('/').filter(|s| !s.is_empty()) {
            p = format!("{p}/{part}");
            let hit = self.dirs.borrow().get(&p).cloned();
            at = match hit { Some(h) => h, None => { let h: DirHandle = named(part, |n| { let at = at.clone(); async move { at.dir(&n, &JsValue::UNDEFINED).await } }).await.map_err(|e| translate(e, &p, Code::ENOTDIR))?.unchecked_into(); self.dirs.borrow_mut().insert(p.clone(), h.clone()); h } };
        }
        Ok(at)
    }
    /// The containing directory. Cached handles go stale when folders are changed outside URE, so a miss is retried afresh.
    async fn file(&self, path: &str, create: bool) -> Result<FileHandle> {
        let options = if create { js::create() } else { JsValue::UNDEFINED };
        let now = js_sys::Date::now();
        // A name that the browser refuses cannot exist.
        let absent = |e: Error| if e.code == Code::EINVAL && !create { Error::new(Code::ENOENT, path) } else { e };
        for attempt in 0.. {
            let cached = !self.dirs.borrow().is_empty() && (create || now - self.renewed.get() > BELIEVED_MS);
            let r = match self.dir(dirname(path)).await { Ok(d) => named(basename(path), |n| { let (d, o) = (d.clone(), options.clone()); async move { d.file(&n, &o).await } }).await.map_err(|e| absent(translate(e, path, Code::EISDIR))), Err(e) => Err(absent(e)) };
            match r { Ok(h) => return Ok(h.unchecked_into()), Err(e) if e.code == Code::ENOENT && cached && attempt == 0 => { self.renewed.set(now); self.dirs.borrow_mut().clear(); } Err(e) => return Err(e) }
        }
        unreachable!()
    }
    async fn contents(&self, h: &FileHandle, path: &str) -> Result<web_sys::File> { Ok(h.get_file().await.map_err(|e| translate(e, path, Code::EISDIR))?.unchecked_into()) }
    async fn stat_file(&self, h: &FileHandle, path: &str) -> Result<BackendStat> { Ok(stat_of(&self.contents(h, path).await?)) }
    async fn entries(&self, path: &str) -> Result<Vec<(String, NodeKind)>> {
        let it = self.dir(path).await?.entries();
        let mut out = vec![];
        loop {
            let next = JsFuture::from(it.next().map_err(js::io_error)?).await.map_err(|e| translate(e, path, Code::ENOTDIR))?;
            if js::get(&next, "done").is_truthy() { return Ok(out); }
            let pair: Array = js::get(&next, "value").unchecked_into();
            let file = js::get(&pair.get(1), "kind").as_string().as_deref() == Some("file");
            let name = pair.get(0).as_string().unwrap_or_default();
            // Chrome's own swap files for writes in progress.
            if file && name.ends_with(".crswap") { continue; }
            out.push((shown(&name), if file { NodeKind::File } else { NodeKind::Dir }));
        }
    }
}
#[async_trait(?Send)]
impl Backend for HandleBackend {
    fn changed_outside(&self, path: &str) { self.changed(path); }
    async fn stat(&self, path: &str) -> Result<BackendStat> {
        if path == "/" { return Ok(DIR); }
        let now = js_sys::Date::now();
        if self.seen.borrow().get(path).is_some_and(|t| (0.0..BELIEVED_MS).contains(&(now - t))) { return Ok(DIR); }
        let changes = self.changes.get();
        match self.file(path, false).await { Ok(h) => { let s = self.stat_file(&h, path).await?; Ok(if self.changes.get() == changes { self.known(path, s) } else { s }) } Err(e) if e.code == Code::EISDIR => { self.seen.borrow_mut().insert(path.into(), now); Ok(DIR) } Err(e) => Err(e) }
    }
    async fn list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> {
        let (now, changes) = (js_sys::Date::now(), self.changes.get());
        let l = match self.entries(path).await { Err(e) if e.code == Code::ENOENT && path != "/" => { self.dirs.borrow_mut().clear(); self.entries(path).await } r => r }?;
        if self.changes.get() == changes { let mut all = self.lists.borrow_mut(); all.retain(|_, (t, _)| now - *t < BELIEVED_MS); all.insert(path.into(), (now, l.clone())); }
        Ok(l)
    }
    async fn glance(&self, path: &str) -> Result<BackendStat> {
        if path == "/" { return Ok(DIR); }
        let recent = |t: f64| (0.0..BELIEVED_MS).contains(&(js_sys::Date::now() - t));
        if let Some((t, s)) = self.stats.borrow().get(path) && recent(*t) { return Ok(*s); }
        // Programs look for many files that are not there.
        if let Some((t, l)) = self.lists.borrow().get(dirname(path)) && recent(*t) && !l.iter().any(|(n, _)| n == basename(path)) { return Err(Error::new(Code::ENOENT, path)); }
        self.stat(path).await
    }
    async fn glance_list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> {
        if let Some((t, l)) = self.lists.borrow().get(path) && (0.0..BELIEVED_MS).contains(&(js_sys::Date::now() - t)) { return Ok(l.clone()); }
        self.list(path).await
    }
    async fn open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> {
        if path == "/" { return Err(Error::new(Code::EISDIR, path)); }
        let f = self.contents(&self.file(path, false).await?, path).await?;
        Ok((stat_of(&f), Rc::new(FileBlob(f, path.into()))))
    }
    async fn create_file(&self, path: &str) -> Result<BackendStat> { let h = self.file(path, true).await; self.changed(path); let h = h?; self.stat_file(&h, path).await }
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat> {
        let h = self.file(path, true).await?;
        self.changes.set(self.changes.get().wrapping_add(1)); self.stats.borrow_mut().remove(path);
        if self.lists.borrow().get(dirname(path)).is_none_or(|(_, l)| !l.iter().any(|(n, _)| n == basename(path))) { self.changed(path); }
        let fail = |e| translate(e, path, Code::EISDIR);
        if self.in_place {
            let f = h.create_sync_access_handle().await.map_err(fail)?.unchecked_into::<SyncFile>();
            let r = f.truncate(0.0).and_then(|_| f.write_sync(data));
            f.close_sync();
            let n = r.map_err(fail)?;
            if n as usize != data.len() { return Err(Error::new(Code::ENOSPC, path)); }
            return self.stat_file(&h, path).await;
        }
        let w: Writable = h.create_writable().await.map_err(fail)?.unchecked_into();
        if let Err(e) = w.write(&Uint8Array::from(data)).await { w.abort().await.ok(); return Err(fail(e)); }
        // The file is replaced in one step here.
        let closed = w.close().await;
        self.changes.set(self.changes.get().wrapping_add(1)); self.stats.borrow_mut().remove(path);
        closed.map_err(fail)?;
        Ok(self.known(path, self.stat_file(&h, path).await?))
    }
    async fn mkdir(&self, path: &str) -> Result<()> {
        match self.stat(path).await { Ok(_) => return Err(Error::new(Code::EEXIST, path)), Err(e) if e.code != Code::ENOENT => return Err(e), _ => {} }
        let d = self.dir(dirname(path)).await?;
        let made = named(basename(path), |n| { let d = d.clone(); async move { d.dir(&n, &js::create()).await } }).await;
        self.changed(path);
        made.map_err(|e| translate(e, path, Code::ENOTDIR))?;
        Ok(())
    }
    async fn remove(&self, path: &str) -> Result<()> {
        let d = self.dir(dirname(path)).await?;
        let gone = named(basename(path), |n| { let d = d.clone(); async move { d.remove_entry(&n).await } }).await;
        self.changed(path);
        gone.map_err(|e| translate(e, path, Code::ENOTDIR))?;
        self.dirs.borrow_mut().retain(|k, _| !vfs::path::within(k, path));
        self.seen.borrow_mut().remove(path);
        Ok(())
    }
    async fn move_file(&self, from: &str, to: &str) -> Result<bool> {
        if !movable(from) || !movable(to) { return Ok(false); }
        let h = self.file(from, false).await?;
        let dir = self.dir(dirname(to)).await?;
        if js::get(&h, "move").is_undefined() { return Ok(false); }
        // Any refusal falls back to copying; the source is still in place.
        let moved = named(basename(to), |n| { let (h, dir) = (h.clone(), dir.clone()); async move { h.move_to(&dir, &n).await } }).await.is_ok();
        self.changed(from); self.changed(to);
        Ok(moved)
    }
}
