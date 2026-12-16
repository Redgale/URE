//! Storage behind a directory handle: the user's folder, or the browser's private file system.
use crate::js::{self, DirHandle, FileHandle, Writable};
use async_trait::async_trait;
use js_sys::{Array, Uint8Array};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use usi::{Code, Error, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob, path::{basename, dirname}};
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

pub struct HandleBackend { root: DirHandle, dirs: RefCell<HashMap<String, DirHandle>> }
const DIR: BackendStat = BackendStat { kind: NodeKind::Dir, size: 0, mtime_ms: 0.0 };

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
    pub fn new(root: DirHandle) -> Self { HandleBackend { root, dirs: RefCell::default() } }
    async fn dir(&self, path: &str) -> Result<DirHandle> {
        let mut at = self.root.clone();
        let mut p = String::new();
        for part in path.split('/').filter(|s| !s.is_empty()) {
            p = format!("{p}/{part}");
            let hit = self.dirs.borrow().get(&p).cloned();
            at = match hit { Some(h) => h, None => { let h: DirHandle = at.dir(part, &JsValue::UNDEFINED).await.map_err(|e| translate(e, &p, Code::ENOTDIR))?.unchecked_into(); self.dirs.borrow_mut().insert(p.clone(), h.clone()); h } };
        }
        Ok(at)
    }
    /// The containing directory. Cached handles go stale when folders are changed outside URE, so a miss is retried afresh.
    async fn file(&self, path: &str, create: bool) -> Result<FileHandle> {
        let options = if create { js::create() } else { JsValue::UNDEFINED };
        for attempt in 0.. {
            let cached = !self.dirs.borrow().is_empty();
            let r = match self.dir(dirname(path)).await { Ok(d) => d.file(basename(path), &options).await.map_err(|e| translate(e, path, Code::EISDIR)), Err(e) => Err(e) };
            match r { Ok(h) => return Ok(h.unchecked_into()), Err(e) if e.code == Code::ENOENT && cached && attempt == 0 => self.dirs.borrow_mut().clear(), Err(e) => return Err(e) }
        }
        unreachable!()
    }
    async fn contents(&self, h: &FileHandle, path: &str) -> Result<web_sys::File> { Ok(h.get_file().await.map_err(|e| translate(e, path, Code::EISDIR))?.unchecked_into()) }
    async fn stat_file(&self, h: &FileHandle, path: &str) -> Result<BackendStat> { let f = self.contents(h, path).await?; Ok(BackendStat { kind: NodeKind::File, size: f.size() as u64, mtime_ms: f.last_modified() }) }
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
            out.push((name, if file { NodeKind::File } else { NodeKind::Dir }));
        }
    }
}
#[async_trait(?Send)]
impl Backend for HandleBackend {
    async fn stat(&self, path: &str) -> Result<BackendStat> {
        if path == "/" { return Ok(DIR); }
        match self.file(path, false).await { Ok(h) => self.stat_file(&h, path).await, Err(e) if e.code == Code::EISDIR => Ok(DIR), Err(e) => Err(e) }
    }
    async fn list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> {
        match self.entries(path).await { Err(e) if e.code == Code::ENOENT && path != "/" => { self.dirs.borrow_mut().clear(); self.entries(path).await } r => r }
    }
    async fn read(&self, path: &str) -> Result<Rc<dyn Blob>> { let h = self.file(path, false).await?; Ok(Rc::new(FileBlob(self.contents(&h, path).await?, path.into()))) }
    async fn create_file(&self, path: &str) -> Result<BackendStat> { let h = self.file(path, true).await?; self.stat_file(&h, path).await }
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat> {
        let h = self.file(path, true).await?;
        let fail = |e| translate(e, path, Code::EISDIR);
        let w: Writable = h.create_writable().await.map_err(fail)?.unchecked_into();
        if let Err(e) = w.write(&Uint8Array::from(data)).await { w.abort().await.ok(); return Err(fail(e)); }
        // The file is replaced in one step here.
        w.close().await.map_err(fail)?;
        self.stat_file(&h, path).await
    }
    async fn mkdir(&self, path: &str) -> Result<()> {
        match self.stat(path).await { Ok(_) => return Err(Error::new(Code::EEXIST, path)), Err(e) if e.code != Code::ENOENT => return Err(e), _ => {} }
        self.dir(dirname(path)).await?.dir(basename(path), &js::create()).await.map_err(|e| translate(e, path, Code::ENOTDIR))?;
        Ok(())
    }
    async fn remove(&self, path: &str) -> Result<()> {
        self.dir(dirname(path)).await?.remove_entry(basename(path)).await.map_err(|e| translate(e, path, Code::ENOTDIR))?;
        self.dirs.borrow_mut().retain(|k, _| !vfs::path::within(k, path));
        Ok(())
    }
    async fn move_file(&self, from: &str, to: &str) -> Result<bool> {
        let h = self.file(from, false).await?;
        let dir = self.dir(dirname(to)).await?;
        if js::get(&h, "move").is_undefined() { return Ok(false); }
        // Any refusal falls back to copying; the source is still in place.
        Ok(h.move_to(&dir, basename(to)).await.is_ok())
    }
}
