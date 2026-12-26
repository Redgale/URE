//! Storage behind a directory handle: the user's folder, or the browser's private file system.
use crate::js::{self, DirHandle, FileHandle, SyncFile, Writable};
use async_trait::async_trait;
use js_sys::{Array, Uint8Array};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, HashMap, HashSet, VecDeque}, ops::Bound, rc::{Rc, Weak}};
use usi::{Changes, Code, Error, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob, Heard, Outside, names::{on_disk, otherwise, repository, shown}, path::{basename, dirname}};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};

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

/// A piece of memory that the browser keeps, and may put onto the disk.
pub struct Piece(pub web_sys::Blob);
#[async_trait(?Send)]
impl Blob for Piece {
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        if start >= end { return Ok(vec![]); }
        let part = self.0.slice_with_f64_and_f64(start as f64, end as f64).map_err(js::io_error)?;
        Ok(Uint8Array::new(&JsFuture::from(part.array_buffer()).await.map_err(js::io_error)?).to_vec())
    }
}

pub struct HandleBackend {
    /// Writes files in place instead of replacing them in one step. Only the browser's own storage can do this, only in a worker, and
    /// in Firefox it is many times faster. For files that can simply be written again after an interruption.
    pub in_place: bool,
    root: DirHandle, dirs: RefCell<HashMap<String, DirHandle>>, seen: RefCell<HashMap<String, f64>>,
    /// The browser tells what others change in the folder (`watch`), so what is known stays true until then.
    watched: Cell<bool>,
    /// Everything that happened in the folder before this has been told (`listen`).
    proved: Cell<f64>, /** Questions whether that is so: how many there were and when the last was, and when those were that nothing was heard of yet. */ beats: Cell<(u32, f64)>, asked_at: RefCell<VecDeque<(u32, f64)>>, me: RefCell<Weak<HandleBackend>>,
    /// How much has been heard of (`Backend::changes`).
    heard: Cell<Changes>,
    /// The folder without a listing where somebody looked last, and how many times in a row.
    misses: RefCell<(String, u32)>,
    /// The folder where somebody asks about one file after another, and how many times so far.
    row: RefCell<(String, usize)>,
    /// What folders contained a moment ago.
    lists: RefCell<BTreeMap<String, Known<Vec<(String, NodeKind)>>>>, /** Questions to the browser under way. Whatever changes meanwhile strikes those out whose answer it may make wrong. */ asking: RefCell<Vec<Question>>, /** What we make and take away and the browser has not told yet. It may tell before it answers us. */ made: RefCell<HashSet<String>>, taken: RefCell<HashSet<String>>, asked: Cell<u32>, /** Files that were looked at a moment ago. None: nothing is there. */ stats: RefCell<BTreeMap<String, Known<Option<BackendStat>>>>,
    /** The browser's names for files, which stay good while the file is there. */ handles: RefCell<HashMap<String, FileHandle>>,
    /** Files as they were opened. */ files: RefCell<BTreeMap<String, Known<web_sys::File>>>, /** When all directory handles were last thrown away. */ renewed: Cell<f64>, /** Who wants to hear what changes here. */ listener: RefCell<Option<Heard>> }
type Known<T> = (f64, T);
/// Its number, what it is about, and what we made (or took away) in that folder meanwhile.
type Question = (u32, String, Vec<(String, Option<NodeKind>)>);
/// How long anything is believed while the browser tells about changes. It cannot tell what other computers change on a network drive.
const WATCHED_MS: f64 = 30_000.0;
/// For how long that is so after it was made sure, and how often it is, while somebody asks.
const PROVED_MS: f64 = 2500.0;
const BEAT_MS: f64 = 700.0;
/// Files that come and go to hear of it, with a number behind.
const BEAT: &str = "/.ure/heard-";
const LISTED_AFTER: u32 = 4;
/// How many files are asked about together at most, for a program that goes through a folder.
const TOGETHER: usize = 32;
/// How much is remembered before what is too old goes.
const REMEMBERED_MAX: usize = 20_000;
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
/// A `.git` from outside is what it is for programs too: read, and written as far as the browser allows. URE's own has the second form.
async fn named<T, F: std::future::Future<Output = std::result::Result<T, JsValue>>>(dir: &DirHandle, name: &str, call: impl Fn(String) -> F) -> std::result::Result<T, JsValue> {
    if repository(name) { return call(if outside(dir, name).await { name.into() } else { otherwise(name) }).await; }
    match call(on_disk(name)).await { Err(e) if js::get(&e, "name").as_string().as_deref() == Some("TypeError") => call(otherwise(name)).await, r => r }
}
/// The repository that a path is in or names: `/a/.git` for `/a/.git/config`.
fn repository_of(path: &str) -> Option<&str> {
    let at = path.match_indices('/').map(|(i, _)| i + 1).find(|&i| repository(path[i..].split('/').next().unwrap_or("")))?;
    Some(&path[..path[at..].find('/').map_or(path.len(), |n| at + n)])
}
/// Whether the folder has something of exactly this name. Any other answer than that there is nothing counts as yes.
async fn outside(dir: &DirHandle, name: &str) -> bool { !dir.dir(name, &JsValue::UNDEFINED).await.is_err_and(|e| js::get(&e, "name").as_string().as_deref() == Some("NotFoundError")) }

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
        "AbortError" if js::describe(&e).contains("Safe Browsing") => Error::new(Code::EIO, format!("the browser refuses to save {path}, because its protection (Safe Browsing) takes it for dangerous or cannot check it")),
        // The computer's own limit counts the way to the user's folder too, and the browser does not say that it was this.
        _ if path.len() > 3500 => Error::new(Code::ENAMETOOLONG, path),
        _ => Error::new(Code::EIO, format!("{path} ({})", js::describe(&e))),
    }
}
/// A question under way.
struct Asked<'a>(&'a HandleBackend, u32);
impl Asked<'_> { /** Whether nothing happened that makes the answer wrong. */ fn holds(&self) -> bool { self.0.asking.borrow().iter().any(|q| q.0 == self.1) } }
impl Drop for Asked<'_> { fn drop(&mut self) { self.0.asking.borrow_mut().retain(|q| q.0 != self.1); } }
impl HandleBackend {
    pub fn new(root: DirHandle) -> Self {
        HandleBackend { in_place: false, root, dirs: RefCell::default(), seen: RefCell::default(), watched: Cell::default(), proved: Cell::default(), beats: Cell::default(), asked_at: RefCell::default(), me: RefCell::default(), heard: Cell::default(), misses: RefCell::default(), row: RefCell::default(), lists: RefCell::default(), asking: RefCell::default(), asked: Cell::default(), made: RefCell::default(), taken: RefCell::default(), stats: RefCell::default(), files: RefCell::default(), handles: RefCell::default(), renewed: Cell::default(), listener: RefCell::default() }
    }
    /// An entry of a folder may have appeared or gone. To be called after that, so that no listing from before is kept.
    fn count(&self, names: bool) { let mut c = self.heard.get(); if names { c.names = c.names.wrapping_add(1); } c.contents = c.contents.wrapping_add(1); self.heard.set(c); }
    fn changed(&self, path: &str) { self.count(true); self.stir(path); self.lists.borrow_mut().remove(dirname(path)); self.handles.borrow_mut().remove(path); self.stats.borrow_mut().remove(path); self.files.borrow_mut().remove(path); }
    fn ask(&self, path: &str) -> Asked<'_> { let id = self.asked.get().wrapping_add(1); self.asked.set(id); self.asking.borrow_mut().push((id, path.into(), vec![])); Asked(self, id) }
    fn stir(&self, path: &str) { self.asking.borrow_mut().retain(|(_, q, _)| q != dirname(path) && !vfs::path::within(q, path)); }
    /// We made this, or took it away. The listing of its folder goes on being right.
    fn came(&self, path: &str, kind: NodeKind) { self.listed(path, Some(kind)); }
    fn went(&self, path: &str) { self.listed(path, None); }
    fn listed(&self, path: &str, kind: Option<NodeKind>) {
        self.asking.borrow_mut().retain_mut(|(_, q, news)| { if q == dirname(path) { news.push((basename(path).into(), kind)); } q == dirname(path) || !vfs::path::within(q, path) });
        self.stats.borrow_mut().remove(path); self.files.borrow_mut().remove(path); self.handles.borrow_mut().remove(path);
        if let Some((_, l)) = self.lists.borrow_mut().get_mut(dirname(path)) {
            l.retain(|(n, _)| n != basename(path));
            if let Some(k) = kind { l.push((basename(path).into(), k)); }
        }
    }
    /// What a listing says about a name, if there is one to believe.
    fn in_list(&self, path: &str) -> Option<bool> { self.lists.borrow().get(dirname(path)).filter(|(t, _)| self.recent(*t)).map(|(_, l)| l.iter().any(|(n, _)| n == basename(path))) }
    /// Remembers how we left a file.
    fn known(&self, path: &str, s: BackendStat) -> BackendStat { self.remember(&self.stats, path, Some(s)); s }
    fn remember<T>(&self, all: &RefCell<BTreeMap<String, Known<T>>>, path: &str, what: T) {
        // Whoever looks once looks again.
        self.told();
        let mut all = all.borrow_mut();
        if all.len() > REMEMBERED_MAX { all.retain(|_, (t, _)| self.recent(*t)); if all.len() > REMEMBERED_MAX / 2 { all.clear(); } }
        all.insert(path.into(), (js_sys::Date::now(), what));
    }
    fn recent(&self, t: f64) -> bool { let (age, told) = (js_sys::Date::now() - t, self.told()); (0.0..if told { WATCHED_MS } else { BELIEVED_MS }).contains(&age) }
    /// Whether the browser has told all that happened until a moment ago. Chrome may be half a minute late: for every new folder it looks
    /// through all that is below the one around it. So a file is made and removed now and then, and what is known counts for longer
    /// only while the browser soon tells of that.
    fn told(&self) -> bool {
        if !self.watched.get() { return false; }
        let (now, (number, asked)) = (js_sys::Date::now(), self.beats.get());
        if !(0.0..BEAT_MS).contains(&(now - asked)) {
            self.beats.set((number.wrapping_add(1), now));
            if let Some(me) = self.me.borrow().upgrade() { spawn_local(async move { me.beat(number).await }); }
        }
        (0.0..PROVED_MS).contains(&(now - self.proved.get()))
    }
    async fn beat(&self, number: u32) {
        let Ok(dir) = self.dir(dirname(BEAT)).await else { return };
        let name = format!("{}{number}", basename(BEAT));
        { let mut all = self.asked_at.borrow_mut(); if all.len() >= 200 { all.pop_front(); } all.push_back((number, js_sys::Date::now())); }
        dir.file(&name, &js::create()).await.ok();
        dir.remove_entry(&name).await.ok();
    }
    /// Has the browser tell what is changed here by others. Without that (only Chrome can), everything is asked again after a second.
    pub async fn watch(self: &Rc<Self>) {
        if js::global("FileSystemObserver").is_undefined() { return; }
        let me = Rc::downgrade(self);
        *self.me.borrow_mut() = me.clone();
        let heard = Closure::<dyn Fn(Array)>::new(move |records: Array| if let Some(me) = me.upgrade() { for r in records.iter() { me.hear(&r); } });
        let Ok(o) = js::FileSystemObserver::new(heard.as_ref().unchecked_ref()) else { return };
        // It lives as long as this worker.
        heard.forget();
        if o.observe(&self.root, &js::object(&[("recursive", true.into())])).await.is_ok() { self.forget(); self.watched.set(true); std::mem::forget(o); }
    }
    fn forget(&self) { self.count(true); self.asking.borrow_mut().clear(); self.made.borrow_mut().clear(); self.taken.borrow_mut().clear(); self.dirs.borrow_mut().clear(); self.seen.borrow_mut().clear(); self.handles.borrow_mut().clear(); self.lists.borrow_mut().clear(); self.stats.borrow_mut().clear(); self.files.borrow_mut().clear(); }
    /// URE's own changes are told as well.
    fn hear(&self, record: &JsValue) {
        let place = |key: &str| js::get(record, key).dyn_into::<Array>().ok().map(|parts| parts.iter().map(|p| format!("/{}", shown(&p.as_string().unwrap_or_default()))).collect::<String>());
        let same = |p: &str| { self.count(false); self.asking.borrow_mut().retain(|(_, q, _)| q != p); self.stats.borrow_mut().remove(p); self.files.borrow_mut().remove(p); };
        match (js::get(record, "type").as_string().as_deref(), place("relativePathComponents"), place("relativePathMovedFrom")) {
            // Its own question, answered. That the file is gone says nothing new.
            (Some(kind), Some(p), _) if p.starts_with(BEAT) => {
                let n: Option<u32> = p[BEAT.len()..].parse().ok().filter(|_| kind == "appeared");
                let mut all = self.asked_at.borrow_mut();
                if let Some(i) = all.iter().position(|a| Some(a.0) == n) { self.proved.set(self.proved.get().max(all[i].1)); all.drain(..=i); }
            }
            // Chrome writes a file of its own first, and then gives it the name of the one that is replaced.
            (Some("moved"), Some(p), Some(from)) if self.in_list(&p) == Some(true) && (from.ends_with(".crswap") || self.in_list(&from) == Some(false)) => { same(&p); self.say(&p, Outside::Modified); }
            (Some(_), Some(p), _) if p.ends_with(".crswap") => {}
            (Some("modified"), Some(p), _) => { same(&p); self.say(&p, Outside::Modified); }
            (Some("appeared"), Some(p), _) if self.made.borrow_mut().remove(&p) => same(&p),
            (Some("disappeared"), Some(p), _) if self.taken.borrow_mut().remove(&p) => {}
            // These say what the listing says already: most often it was URE itself.
            (Some("appeared"), Some(p), _) if self.in_list(&p) == Some(true) && !self.seen.borrow().contains_key(&p) => same(&p),
            (Some("disappeared"), Some(p), _) if self.in_list(&p) == Some(false) => {}
            (Some(kind @ ("appeared" | "disappeared" | "moved")), Some(to), from) => {
                for p in [Some(&to), from.as_ref()].into_iter().flatten() { self.replaced(p); }
                if let Some(from) = from.filter(|f| !f.ends_with(".crswap")) { self.say(&from, Outside::Gone); }
                self.say(&to, if kind == "disappeared" { Outside::Gone } else { Outside::Appeared });
            }
            // Too much happened to tell, or it cannot go on.
            (kind, ..) => { if kind == Some("errored") { self.watched.set(false); } self.forget(); }
        }
    }
    fn say(&self, path: &str, what: Outside) { if let Some(f) = &*self.listener.borrow() { f(path, what); } }
    /// Another file or folder may be here now.
    fn replaced(&self, path: &str) {
        self.changed(path); self.made.borrow_mut().remove(path);
        fn below<T>(all: &RefCell<BTreeMap<String, T>>, path: &str) {
            let (from, to) = (format!("{path}/"), format!("{path}0"));
            let mut all = all.borrow_mut();
            let gone: Vec<String> = all.range::<str, _>((Bound::Included(from.as_str()), Bound::Excluded(to.as_str()))).map(|(k, _)| k.clone()).collect();
            for k in gone { all.remove(&k); }
        }
        self.lists.borrow_mut().remove(path);
        below(&self.lists, path); below(&self.stats, path); below(&self.files, path);
        if self.dirs.borrow().contains_key(path) || self.seen.borrow().contains_key(path) { self.handles.borrow_mut().retain(|k, _| !vfs::path::within(k, path)); self.dirs.borrow_mut().retain(|k, _| !vfs::path::within(k, path)); self.seen.borrow_mut().retain(|k, _| !vfs::path::within(k, path)); }
    }
    async fn dir(&self, path: &str) -> Result<DirHandle> {
        let mut at = self.root.clone();
        let mut p = String::new();
        for part in path.split('/').filter(|s| !s.is_empty()) {
            p = format!("{p}/{part}");
            let hit = self.dirs.borrow().get(&p).cloned();
            // What was looked through a moment ago needs no question.
            if hit.is_none() && self.told() && self.in_list(&p) == Some(false) { return Err(Error::new(Code::ENOENT, p)); }
            at = match hit { Some(h) => h, None => { let h: DirHandle = named(&at, part, |n| { let at = at.clone(); async move { at.dir(&n, &JsValue::UNDEFINED).await } }).await.map_err(|e| translate(e, &p, Code::ENOTDIR))?.unchecked_into(); self.dirs.borrow_mut().insert(p.clone(), h.clone()); h } };
        }
        Ok(at)
    }
    /// Whether this is inside a repository of URE's own (`named`), as seen a moment ago. One that somebody puts beside it is told, and
    /// then the handle is gone from `dirs`.
    fn in_own_repository(&self, path: &str) -> bool {
        let Some(top) = repository_of(path) else { return false };
        self.told() && self.dirs.borrow().get(top).is_some_and(|h| js::get(h, "name").as_string().is_some_and(|n| n == otherwise(basename(top))))
    }
    /// The containing directory. Cached handles go stale when folders are changed outside URE, so a miss is retried afresh.
    async fn file(&self, path: &str, create: bool) -> Result<FileHandle> {
        let options = if create { js::create() } else { JsValue::UNDEFINED };
        let now = js_sys::Date::now();
        // A name that the browser refuses cannot exist.
        let absent = |e: Error| if e.code == Code::EINVAL && !create { Error::new(Code::ENOENT, path) } else { e };
        for attempt in 0.. {
            // Where the browser tells what others do, a handle whose folder is gone was thrown away already.
            let cached = !self.dirs.borrow().is_empty() && !self.told() && (create || now - self.renewed.get() > BELIEVED_MS);
            let r = match self.dir(dirname(path)).await { Ok(d) => named(&d, basename(path), |n| { let (d, o) = (d.clone(), options.clone()); async move { d.file(&n, &o).await } }).await.map_err(|e| absent(translate(e, path, Code::EISDIR))), Err(e) => Err(absent(e)) };
            match r { Ok(h) => return Ok(h.unchecked_into()), Err(e) if e.code == Code::ENOENT && cached && attempt == 0 => { self.renewed.set(now); self.dirs.borrow_mut().clear(); } Err(e) => return Err(e) }
        }
        unreachable!()
    }
    fn keep(&self, path: &str, h: &FileHandle) { let mut all = self.handles.borrow_mut(); if all.len() >= REMEMBERED_MAX { all.clear(); } all.insert(path.into(), h.clone()); }
    /// The file as it is now.
    async fn current(&self, path: &str) -> Result<web_sys::File> {
        let kept = self.handles.borrow().get(path).cloned();
        // It may have gone, or something else may be there.
        if let Some(h) = kept { match self.contents(&h, path).await { Ok(f) => return Ok(f), Err(_) => { self.handles.borrow_mut().remove(path); } } }
        let h = self.file(path, false).await?;
        let f = self.contents(&h, path).await?;
        self.keep(path, &h);
        Ok(f)
    }
    fn own(&self, what: &RefCell<HashSet<String>>, path: &str) { if self.watched.get() { let mut all = what.borrow_mut(); if all.len() >= REMEMBERED_MAX { all.clear(); } all.insert(path.into()); } }
    fn is_folder(&self, path: &str) -> bool { path == "/" || self.seen.borrow().get(path).is_some_and(|t| self.recent(*t)) }
    async fn contents(&self, h: &FileHandle, path: &str) -> Result<web_sys::File> { Ok(h.get_file().await.map_err(|e| translate(e, path, Code::EISDIR))?.unchecked_into()) }
    /// Of a file just written, and whether it is still there. Another program may have removed it since, which does not mean that it was not saved:
    /// it would be written again, and be back.
    async fn saved(&self, h: &FileHandle, path: &str, data: &[u8]) -> Result<(BackendStat, bool)> {
        match self.stat_file(h, path).await {
            Err(e) if e.code == Code::ENOENT => Ok((BackendStat { kind: NodeKind::File, size: data.len() as u64, mtime_ms: js_sys::Date::now() }, false)),
            r => r.map(|st| (st, true)),
        }
    }
    async fn peek(&self, path: &str) -> Result<BackendStat> {
        let asking = self.ask(path);
        let r = self.stat(path).await;
        if r.as_ref().is_err_and(|e| e.code == Code::ENOENT) && asking.holds() { self.remember(&self.stats, path, None); }
        r
    }
    fn listed_folder(&self, path: &str) -> bool { self.lists.borrow().get(dirname(path)).is_some_and(|(_, l)| l.iter().any(|(n, k)| n == basename(path) && *k == NodeKind::Dir)) }
    /// The files that a program will ask about next if it goes through a folder in the order of names, as `find`, `ls -l` and `grep -r` do.
    /// None for the first ones: most programs want only one or two.
    fn next_in_row(&self, path: &str) -> Vec<String> {
        let (dir, name) = (dirname(path), basename(path));
        let count = { let mut row = self.row.borrow_mut(); if row.0 != dir { *row = (dir.into(), 0); } row.1 += 1; if row.1 < 3 { return vec![]; } (4 << (row.1 - 3).min(3)).min(TOGETHER) };
        let (lists, stats) = (self.lists.borrow(), self.stats.borrow());
        let Some((_, l)) = lists.get(dir) else { return vec![] };
        let mut next: Vec<&str> = l.iter().filter(|(n, k)| *k == NodeKind::File && n.as_str() > name).map(|(n, _)| n.as_str()).collect();
        if next.len() > count { next.select_nth_unstable(count); next.truncate(count); }
        next.into_iter().map(|n| vfs::path::join(dir, n)).filter(|p| !stats.get(p).is_some_and(|(t, _)| self.recent(*t))).collect()
    }
    async fn stat_file(&self, h: &FileHandle, path: &str) -> Result<BackendStat> { Ok(stat_of(&self.contents(h, path).await?)) }
    async fn entries(&self, path: &str) -> Result<Vec<(String, NodeKind, JsValue)>> {
        let it = self.dir(path).await?.entries();
        let mut out = vec![];
        loop {
            let next = JsFuture::from(it.next().map_err(js::io_error)?).await.map_err(|e| translate(e, path, Code::ENOTDIR))?;
            if js::get(&next, "done").is_truthy() {
                // Somebody put a .git beside URE's own: theirs counts, here as in `named`.
                let theirs: Vec<String> = out.iter().filter(|e: &&(String, NodeKind, JsValue)| repository(&e.0) && js::get(&e.2, "name").as_string().as_deref() == Some(&e.0)).map(|e| e.0.clone()).collect();
                out.retain(|e| !theirs.contains(&e.0) || js::get(&e.2, "name").as_string().as_deref() == Some(&e.0));
                return Ok(out);
            }
            let pair: Array = js::get(&next, "value").unchecked_into();
            let file = js::get(&pair.get(1), "kind").as_string().as_deref() == Some("file");
            let name = pair.get(0).as_string().unwrap_or_default();
            // Chrome's own swap files for writes in progress.
            if file && name.ends_with(".crswap") { continue; }
            out.push((shown(&name), if file { NodeKind::File } else { NodeKind::Dir }, pair.get(1)));
        }
    }
}
#[async_trait(?Send)]
impl Backend for HandleBackend {
    fn on_outside(&self, heard: Heard) { *self.listener.borrow_mut() = Some(heard); }
    fn changed_outside(&self, path: &str) { self.changed(path); }
    fn changes(&self) -> Option<Changes> { (self.watched.get() && (0.0..PROVED_MS).contains(&(js_sys::Date::now() - self.proved.get()))).then(|| self.heard.get()) }
    async fn stat(&self, path: &str) -> Result<BackendStat> {
        if path == "/" { return Ok(DIR); }
        let now = js_sys::Date::now();
        if self.seen.borrow().get(path).is_some_and(|t| (0.0..BELIEVED_MS).contains(&(now - t))) { return Ok(DIR); }
        let asking = self.ask(path);
        match self.current(path).await { Ok(f) => { let s = stat_of(&f); Ok(if asking.holds() { self.known(path, s) } else { s }) } Err(e) if e.code == Code::EISDIR => { self.seen.borrow_mut().insert(path.into(), now); Ok(DIR) } Err(e) => Err(e) }
    }
    async fn list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> {
        let asking = self.ask(path);
        let found = match self.entries(path).await { Err(e) if e.code == Code::ENOENT && path != "/" => { self.dirs.borrow_mut().clear(); self.entries(path).await } r => r }?;
        let news = self.asking.borrow().iter().find(|q| q.0 == asking.1).map(|q| q.2.clone());
        // The browser gives what it would be asked for next: a handle of each.
        if let Some(news) = &news {
            for (name, kind, h) in &found {
                if news.iter().any(|(n, _)| n == name) { continue; }
                let p = vfs::path::join(path, name);
                if *kind == NodeKind::File { self.keep(&p, h.unchecked_ref()); } else { self.dirs.borrow_mut().entry(p).or_insert_with(|| h.clone().unchecked_into()); }
            }
        }
        let mut l: Vec<_> = found.into_iter().map(|(name, kind, _)| (name, kind)).collect();
        if let Some(news) = news {
            for (name, kind) in news { l.retain(|(n, _)| *n != name); if let Some(k) = kind { l.push((name, k)); } }
            self.remember(&self.lists, path, l.clone());
        }
        Ok(l)
    }
    async fn glance(&self, path: &str) -> Result<BackendStat> {
        if self.is_folder(path) { return Ok(DIR); }
        let absent = || Err(Error::new(Code::ENOENT, path));
        if let Some((t, s)) = self.stats.borrow().get(path) && self.recent(*t) { return s.map_or_else(absent, Ok); }
        // Programs look for many files that are not there. After a few in one folder it is quicker to know them all.
        match self.in_list(path) {
            Some(false) => return absent(),
            Some(true) if self.listed_folder(path) => return Ok(DIR),
            Some(true) => { let next = self.next_in_row(path); if !next.is_empty() { return futures::future::join(self.peek(path), futures::future::join_all(next.iter().map(|p| self.peek(p)))).await.0; } }
            None if self.watched.get() => {
                let often = { let mut m = self.misses.borrow_mut(); if m.0 != dirname(path) { *m = (dirname(path).into(), 0); } m.1 += 1; if m.1 == LISTED_AFTER { m.1 = 0; true } else { false } };
                if often && self.list(dirname(path)).await.is_ok() && self.in_list(path) == Some(false) { return absent(); }
            }
            _ => {}
        }
        self.peek(path).await
    }
    async fn glance_list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> {
        if let Some((t, l)) = self.lists.borrow().get(path) && self.recent(*t) { return Ok(l.clone()); }
        self.list(path).await
    }
    async fn open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> {
        if path == "/" { return Err(Error::new(Code::EISDIR, path)); }
        let f = self.current(path).await?;
        Ok((stat_of(&f), Rc::new(FileBlob(f, path.into()))))
    }
    async fn glance_open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> {
        if self.is_folder(path) { return Err(Error::new(Code::EISDIR, path)); }
        let folder = |e: Error| { if e.code == Code::EISDIR { self.seen.borrow_mut().insert(path.into(), js_sys::Date::now()); } e };
        if !self.watched.get() { return self.open(path).await.map_err(folder); }
        let known = self.files.borrow().get(path).filter(|(t, _)| self.recent(*t)).map(|(_, f)| f.clone());
        if let Some(f) = known { return Ok((stat_of(&f), Rc::new(FileBlob(f, path.into())))); }
        let gone = self.stats.borrow().get(path).is_some_and(|(t, s)| s.is_none() && self.recent(*t)) || self.in_list(path) == Some(false);
        if gone { return Err(Error::new(Code::ENOENT, path)); }
        let asking = self.ask(path);
        let f = self.current(path).await.map_err(folder)?;
        if asking.holds() { self.known(path, stat_of(&f)); self.remember(&self.files, path, f.clone()); }
        Ok((stat_of(&f), Rc::new(FileBlob(f, path.into()))))
    }
    async fn create_file(&self, path: &str) -> Result<BackendStat> { self.own(&self.made, path); let h = self.file(path, true).await; if h.is_ok() { self.came(path, NodeKind::File); } else { self.made.borrow_mut().remove(path); } let h = h?; let s = self.stat_file(&h, path).await?; self.keep(path, &h); Ok(self.known(path, s)) }
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat> {
        // In repositories from outside the browser is always asked, see `may_write`.
        let kept = if self.in_place || repository_of(path).is_some() && !self.in_own_repository(path) { None } else { self.handles.borrow().get(path).cloned() };
        let begun = match &kept { Some(h) => h.create_writable().await.ok(), None => None };
        let h = match kept { Some(h) if begun.is_some() => h, _ => self.file(path, true).await? };
        self.stir(path); self.stats.borrow_mut().remove(path); self.files.borrow_mut().remove(path);
        self.came(path, NodeKind::File);
        let fail = |e| translate(e, path, Code::EISDIR);
        if self.in_place {
            let f = h.create_sync_access_handle().await.map_err(fail)?.unchecked_into::<SyncFile>();
            let r = f.truncate(0.0).and_then(|_| f.write_sync(data));
            f.close_sync();
            let n = r.map_err(fail)?;
            if n as usize != data.len() { return Err(Error::new(Code::ENOSPC, path)); }
            return self.saved(&h, path, data).await.map(|(st, _)| st);
        }
        let w: Writable = match begun { Some(w) => w, None => h.create_writable().await.map_err(fail)? }.unchecked_into();
        if let Err(e) = w.write(&Uint8Array::from(data)).await { w.abort().await.ok(); return Err(fail(e)); }
        // The file is replaced in one step here.
        let closed = w.close().await;
        self.stir(path); self.stats.borrow_mut().remove(path); self.files.borrow_mut().remove(path);
        closed.map_err(fail)?;
        let (st, there) = self.saved(&h, path, data).await?;
        if !there { self.handles.borrow_mut().remove(path); return Ok(st); }
        self.keep(path, &h);
        Ok(self.known(path, st))
    }
    async fn may_write(&self, path: &str) -> Result<()> {
        let Some(top) = repository_of(path) else { return Ok(()) };
        if self.in_own_repository(path) || !outside(&self.dir(dirname(top)).await?, basename(top)).await { return Ok(()); }
        // Of a repository that came from outside, the browser lets pages write some files and others not. Only it knows which, and it says so
        // (Chrome 159) only to who asks for the file to be made, which leaves one that is there alone.
        match self.file(path, false).await { Err(e) if e.code == Code::ENOENT => return Ok(()), h => h? };
        self.file(path, true).await.map(drop).map_err(|_| Error::new(Code::EACCES, format!("the browser protects {path}")))
    }
    async fn mkdir(&self, path: &str) -> Result<()> {
        match self.stat(path).await { Ok(_) => return Err(Error::new(Code::EEXIST, path)), Err(e) if e.code != Code::ENOENT => return Err(e), _ => {} }
        let d = self.dir(dirname(path)).await?;
        self.own(&self.made, path);
        let made = named(&d, basename(path), |n| { let d = d.clone(); async move { d.dir(&n, &js::create()).await } }).await;
        let made = made.map_err(|e| { self.made.borrow_mut().remove(path); self.changed(path); translate(e, path, Code::ENOTDIR) })?;
        self.came(path, NodeKind::Dir);
        self.dirs.borrow_mut().insert(path.into(), made.unchecked_into());
        // Nothing is in it yet.
        if self.watched.get() { self.remember(&self.lists, path, vec![]); }
        Ok(())
    }
    async fn remove(&self, path: &str) -> Result<()> {
        let d = self.dir(dirname(path)).await?;
        self.own(&self.taken, path);
        let gone = named(&d, basename(path), |n| { let d = d.clone(); async move { d.remove_entry(&n).await } }).await;
        gone.map_err(|e| { self.taken.borrow_mut().remove(path); self.changed(path); translate(e, path, Code::ENOTDIR) })?;
        self.went(path);
        self.lists.borrow_mut().remove(path);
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
        let moved = named(&dir, basename(to), |n| { let (h, dir) = (h.clone(), dir.clone()); async move { h.move_to(&dir, &n).await } }).await.is_ok();
        if moved { self.went(from); self.came(to, NodeKind::File); } else { self.changed(from); self.changed(to); }
        Ok(moved)
    }
}
