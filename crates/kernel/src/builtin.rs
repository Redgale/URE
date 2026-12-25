//! Packages that come with URE, such as the C compiler. They are ordinary packages that `pkg` knows, but URE puts them in
//! place itself, directly on storage and from one compressed stream, so that only a small part is in memory at a time.
use crate::{path, root::{hash, mkdirp, read}, wait::Waiters};
use futures::stream::{self, StreamExt, TryStreamExt};
use pkg::{Installed, Manifest};
use serde::{Deserialize, Serialize};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet}, io::Read, ops::Bound, rc::Rc};
use usi::{Code, Error, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob};

/// Records what was put in place. Without it, everything is put in place again, including what the user removed.
pub const STATE: &str = "/var/state/builtin.json";
/// Files written at the same time. Each is a few round trips to the browser.
const AT_ONCE: usize = 48;
/// What a file costs besides its bytes, for the progress display.
const PER_FILE: u64 = 32 << 10;

/// What was put in place, so that packages the user removed stay removed.
#[derive(Default, Serialize, Deserialize)]
struct State { id: String, names: BTreeSet<String> }
/// The start of the stream: each package's manifest as JSON, and its files. Their contents follow in this order.
#[derive(Serialize, Deserialize)]
struct Header { packages: Vec<(String, Vec<(String, u64)>)> }

/// Makes the stream. The same input always gives the same bytes. In a new folder, files arrive in this order: those of a package that `when`
/// gives the lowest number first.
pub fn pack(packages: Vec<(Manifest, Vec<(String, Vec<u8>)>)>, when: &dyn Fn(&str) -> u8) -> Result<Vec<u8>> {
    let mut data = vec![];
    let packages = packages.into_iter().map(|(mut m, mut files)| {
        m.files = files.iter().map(|(p, d)| (p.clone(), hash(d))).collect();
        // The programs menu waits for all shortcuts. Otherwise, files of one kind next to each other compress better.
        files.sort_by(|(a, _), (b, _)| { let key = |p: &str| (!p.contains("/share/applications/"), when(p), path::basename(p).rsplit_once('.').map(|e| e.1.to_string()), p.to_string()); key(a).cmp(&key(b)) });
        Ok((serde_json::to_string(&m).map_err(json)?, files.into_iter().map(|(p, d)| { data.extend(&d); (p, d.len() as u64) }).collect()))
    }).collect::<Result<_>>()?;
    let header = usi::encode(&Header { packages });
    Ok([&(header.len() as u32).to_le_bytes()[..], &header, &data].concat())
}
pub fn id(stream: &[u8]) -> String { hash(stream) }

fn json(e: serde_json::Error) -> Error { Error::new(Code::EIO, e.to_string()) }
async fn state(b: &dyn Backend) -> Result<State> { Ok(read(b, STATE).await?.and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()) }
async fn save<T: Serialize>(b: &dyn Backend, at: &str, what: &T) -> Result<()> {
    mkdirp(b, path::dirname(at)).await?;
    b.write(at, &serde_json::to_vec_pretty(what).map_err(json)?).await.map(|_| ())
}
/// Whether a folder with this `STATE` has the packages with this id.
pub fn is_current(state: &[u8], id: &str) -> bool { serde_json::from_slice::<State>(state).is_ok_and(|s| s.id == id) }

/// Counts and hashes what is read, to know the id at the end.
struct Counted<R> { from: R, sum: sha2::Sha256 }
impl<R: Read> Counted<R> {
    fn take(&mut self, len: u64) -> Result<Vec<u8>> {
        let mut b = vec![0; usize::try_from(len).map_err(|_| Code::EFBIG)?];
        self.from.read_exact(&mut b).map_err(|e| Error::new(Code::EIO, format!("the programs inside this page are damaged: {e}")))?;
        sha2::Digest::update(&mut self.sum, &b);
        Ok(b)
    }
}

/// What `place` tells while it works.
pub enum Step { /** First: every file that it will write. */ Coming(Vec<String>), /** This one is as it should be. */ Here(String), /** What is done, and the total. */ Progress(u64, u64) }

/// Puts the packages in place. Can be interrupted and repeated. Files that `can_wait` are kept in memory and written after all others.
pub async fn place(b: &dyn Backend, stream: impl Read, can_wait: &dyn Fn(&str) -> bool, say: &dyn Fn(Step)) -> Result<()> {
    struct Work { files: Vec<(String, u64)>, at: String, /** Else the user has it already, or removed it. */ wanted: bool, now: Installed }
    let mut from = Counted { from: stream, sum: sha2::Digest::new() };
    let len = u32::from_le_bytes(from.take(4)?.try_into().expect("four bytes"));
    let header: Header = usi::decode(&from.take(len as u64)?)?;
    let before = state(b).await?;
    let total: u64 = header.packages.iter().flat_map(|p| &p.1).map(|f| f.1 + PER_FILE).sum();
    let mut names = before.names.clone();
    let (mut work, mut coming) = (vec![], vec![]);
    for (manifest, files) in header.packages {
        let manifest: Manifest = serde_json::from_str(&manifest).map_err(json)?;
        let at = format!("/var/packages/{}.json", manifest.name);
        let old: Option<Installed> = read(b, &at).await?.and_then(|j| serde_json::from_slice(&j).ok());
        let removed = old.is_none() && before.names.contains(&manifest.name);
        // Without a note of what was put in place, every file is looked at again.
        let same = !before.id.is_empty() && old.as_ref().is_some_and(|o| o.complete && o.manifest == manifest);
        let wanted = !removed && !same;
        names.insert(manifest.name.clone());
        let previous = old.map(|i| { let mut f = i.previous; f.extend(i.manifest.files); f }).unwrap_or_default();
        if wanted { coming.extend(files.iter().map(|f| f.0.clone())); coming.push(at.clone()); }
        work.push(Work { files, at, wanted, now: Installed { manifest, complete: false, previous } });
    }
    let others = if work.iter().any(|w| w.wanted) { taken_over(b, &mut work.iter_mut().filter(|w| w.wanted).map(|w| (w.at.as_str(), &mut w.now)).collect::<Vec<_>>()).await? } else { vec![] };
    coming.push(STATE.into());
    coming.sort();
    say(Step::Coming(coming));
    let (done, from) = (Cell::new(0), RefCell::new(from));
    // What was in the folders before. Asking for each file whether it is there takes as long as a part of writing it.
    let there = RefCell::new(BTreeSet::new());
    let write = async |p: String, data: Vec<u8>, wanted: bool, record: &Installed| {
        if wanted { if there.borrow().contains(&p) { put(b, &p, &data, record).await?; } else { b.write(&p, &data).await?; } say(Step::Here(p)); }
        done.set(done.get() + data.len() as u64 + PER_FILE);
        say(Step::Progress(done.get(), total));
        Ok::<_, Error>(())
    };
    let complete = async |at: String, mut now: Installed| {
        for (p, was) in std::mem::take(&mut now.previous) { if !now.manifest.files.contains_key(&p) && read(b, &p).await?.is_some_and(|c| hash(&c) == was) { b.remove(&p).await?; } }
        now.complete = true;
        save(b, &at, &now).await?;
        say(Step::Here(at));
        Ok::<_, Error>(())
    };
    let mut last = vec![];
    for Work { files, at, wanted, now } in work {
        if wanted {
            save(b, &at, &now).await?;
            for d in files.iter().map(|f| path::dirname(&f.0)).collect::<BTreeSet<_>>() { mkdirp(b, d).await?; let l = b.list(d).await?; there.borrow_mut().extend(l.into_iter().map(|(n, _)| path::join(d, &n))); }
            // Only now that the new owner is known.
            for (_, other_at, other) in others.iter().filter(|o| o.0 == at) { save(b, other_at, other).await?; }
        }
        let (record, from, write, waiting) = (&now, &from, &write, RefCell::new(vec![]));
        let waits = &waiting;
        stream::iter(files).map(|(p, size)| (from.borrow_mut().take(size), p)).map(|(data, p)| async move {
            let data = data?;
            if wanted && can_wait(&p) { waits.borrow_mut().push((p, data)); return Ok(()); }
            write(p, data, wanted, record).await
        }).buffer_unordered(AT_ONCE).try_collect::<Vec<()>>().await?;
        let waiting = waiting.into_inner();
        if !waiting.is_empty() { last.push((at, now, waiting)); } else if wanted { complete(at, now).await?; }
    }
    for (at, now, files) in last {
        let (record, write) = (&now, &write);
        stream::iter(files).map(|(p, data)| write(p, data, true, record)).buffer_unordered(AT_ONCE).try_collect::<Vec<()>>().await?;
        complete(at, now).await?;
    }
    let sum: String = sha2::Digest::finalize(from.into_inner().sum).iter().map(|b: &u8| format!("{b:02x}")).collect();
    save(b, STATE, &State { id: sum, names }).await?;
    say(Step::Here(STATE.into()));
    Ok(())
}
/// Files may move from a package that the user has to one that comes with URE. Notes in the new one how they were, and returns the others'
/// records without them, each with the record of the package that takes something.
async fn taken_over(b: &dyn Backend, new: &mut [(&str, &mut Installed)]) -> Result<Vec<(String, String, Installed)>> {
    let mut changed = vec![];
    // Between two that are both put in place now, only the notes about the old versions change.
    for to in 0..new.len() {
        for from in (0..new.len()).filter(|&from| from != to) {
            let taken: Vec<_> = new[to].1.manifest.files.keys().filter(|p| !new[from].1.manifest.files.contains_key(*p)).filter_map(|p| Some((p.clone(), new[from].1.previous.get(p)?.clone()))).collect();
            for (p, was) in taken { new[from].1.previous.remove(&p); new[to].1.previous.insert(p, was); }
        }
    }
    for (name, _) in b.list("/var/packages").await.unwrap_or_default() {
        let at = format!("/var/packages/{name}");
        if new.iter().any(|(by, _)| *by == at) { continue; }
        let Some(mut other) = read(b, &at).await?.and_then(|j| serde_json::from_slice::<Installed>(&j).ok()) else { continue };
        for (by, now) in new.iter_mut() {
            let taken: Vec<_> = now.manifest.files.keys().filter_map(|p| { let f = other.manifest.files.remove(p); let was = other.previous.remove(p); Some((p.clone(), f.or(was)?)) }).collect();
            if taken.is_empty() { continue; }
            now.previous.extend(taken);
            changed.push((by.to_string(), at.clone(), other.clone()));
        }
    }
    Ok(changed)
}
async fn put(b: &dyn Backend, p: &str, data: &[u8], record: &Installed) -> Result<()> {
    if let Some(c) = read(b, p).await? {
        let sum = hash(&c);
        if record.manifest.files.get(p) == Some(&sum) { return Ok(()); }
        // Like `pkg`: what the user changed, or had there before, is kept next to the new file.
        if record.previous.get(p) != Some(&sum) { b.write(&format!("{p}.yours"), &c).await?; }
    }
    b.write(p, data).await.map(|_| ())
}

/// Storage into which `place` still writes, from another worker. Whoever needs a file that is arriving waits for it; folders show
/// already what they will contain. So a system can be used before all of it is there, and nobody sees a half of it.
pub struct Arriving { real: Rc<dyn Backend>, files: RefCell<BTreeSet<String>>, changed: Waiters }
impl Arriving {
    pub fn new(real: Rc<dyn Backend>) -> Arriving { Arriving { real, files: RefCell::default(), changed: Waiters::default() } }
    pub fn coming(&self, files: Vec<String>) { self.files.borrow_mut().extend(files); }
    pub fn here(&self, path: &str) { self.real.changed_outside(path); self.files.borrow_mut().remove(path); self.changed.wake(); }
    /// Nothing more arrives, whether or not everything did.
    pub fn settled(&self) { for p in std::mem::take(&mut *self.files.borrow_mut()) { self.real.changed_outside(&p); } self.changed.wake(); }
    /// The files that arrive below a folder, by their paths from there.
    fn below(&self, dir: &str) -> BTreeMap<String, NodeKind> {
        let files = self.files.borrow();
        if files.is_empty() { return BTreeMap::new(); }
        let start = format!("{}/", dir.trim_end_matches('/'));
        files.range::<str, _>((Bound::Included(start.as_str()), Bound::Unbounded)).map_while(|p| p.strip_prefix(&start))
            .map(|rest| match rest.split_once('/') { Some((d, _)) => (d.to_string(), NodeKind::Dir), None => (rest.to_string(), NodeKind::File) }).collect()
    }
    async fn whole(&self, path: &str) { self.changed.until(|| (!self.files.borrow().contains(path)).then_some(())).await }
    /// For what changes a file or folder: also nothing below it may still arrive.
    async fn still(&self, path: &str) { self.changed.until(|| (!self.files.borrow().contains(path) && self.below(path).is_empty()).then_some(())).await }
    fn or_folder(&self, path: &str, r: Result<BackendStat>) -> Result<BackendStat> { match r { Err(e) if e.code == Code::ENOENT && !self.below(path).is_empty() => Ok(BackendStat { kind: NodeKind::Dir, size: 0, mtime_ms: 0.0 }), r => r } }
    fn with(&self, dir: &str, r: Result<Vec<(String, NodeKind)>>) -> Result<Vec<(String, NodeKind)>> {
        let more = self.below(dir);
        let mut l = match r { Err(e) if e.code == Code::ENOENT && !more.is_empty() => vec![], r => r? };
        if !more.is_empty() { let known: BTreeSet<String> = l.iter().map(|e| e.0.clone()).collect(); l.extend(more.into_iter().filter(|(n, _)| !known.contains(n))); }
        Ok(l)
    }
    /// The folder of a new file may itself be arriving.
    async fn folder(&self, path: &str) -> Result<()> { let d = path::dirname(path); if self.below(d).is_empty() { Ok(()) } else { mkdirp(&*self.real, d).await } }
}
#[async_trait::async_trait(?Send)]
impl Backend for Arriving {
    async fn may_write(&self, path: &str) -> Result<()> { self.whole(path).await; self.real.may_write(path).await }
    async fn stat(&self, path: &str) -> Result<BackendStat> { self.whole(path).await; let r = self.real.stat(path).await; self.or_folder(path, r) }
    async fn glance(&self, path: &str) -> Result<BackendStat> { self.whole(path).await; let r = self.real.glance(path).await; self.or_folder(path, r) }
    async fn list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> { let r = self.real.list(path).await; self.with(path, r) }
    async fn glance_list(&self, path: &str) -> Result<Vec<(String, NodeKind)>> { let r = self.real.glance_list(path).await; self.with(path, r) }
    async fn open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.whole(path).await; self.real.open(path).await }
    async fn glance_open(&self, path: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.whole(path).await; self.real.glance_open(path).await }
    async fn create_file(&self, path: &str) -> Result<BackendStat> { self.whole(path).await; self.folder(path).await?; self.real.create_file(path).await }
    async fn write(&self, path: &str, data: &[u8]) -> Result<BackendStat> { self.whole(path).await; self.folder(path).await?; self.real.write(path, data).await }
    async fn mkdir(&self, path: &str) -> Result<()> { if !self.below(path).is_empty() { return Err(Error::new(Code::EEXIST, path)); } self.real.mkdir(path).await }
    async fn remove(&self, path: &str) -> Result<()> { self.still(path).await; self.real.remove(path).await }
    fn on_outside(&self, heard: vfs::Heard) { self.real.on_outside(heard); }
    fn changed_outside(&self, path: &str) { self.real.changed_outside(path); }
    fn on_its_way(&self, path: &str) -> bool { self.files.borrow().contains(path) }
    fn changes(&self) -> Option<usi::Changes> { self.real.changes() }
    async fn move_file(&self, from: &str, to: &str) -> Result<bool> { self.still(from).await; self.still(to).await; self.real.move_file(from, to).await }
}
