//! Packages that come with URE, such as the C compiler. They are ordinary packages that `pkg` knows, but all their files lie in
//! one file of the folder, and `packed` shows them where they belong (ADR 0062). This decides what of a folder gives way to them.
use crate::{packed::{Packed, Source}, path, root::{hash, mkdirp, read, read_paths, write_paths}};
use futures::stream::{self, StreamExt, TryStreamExt};
use pkg::{Installed, Manifest};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, rc::Rc};
use usi::{Code, Error, NodeKind, Result};
use vfs::Backend;

/// Records which programs a folder has. Without it, everything is put in place again, including what the user removed.
pub const STATE: &str = "/var/state/builtin.json";
pub const FOLDER: &str = "/.ure/programs";
/// Which files the user removed while the programs were not whole yet, one on each line. `finish` adds them to `removed_file`.
pub(crate) const EARLY: &str = "/.ure/programs/early";
/// Which of these programs' files the user removed.
pub fn removed_file(id: &str) -> String { format!("{FOLDER}/{id}.removed") }
/// The contents lie in files of this size, one behind the other. The browser checks each when it has been written, and whoever wants
/// anything else from the folder waits until it is through with one.
const STORED: u64 = 8 << 20;
pub fn piece_file(id: &str, n: u64) -> String { format!("{FOLDER}/{id}/{n}") }
fn index_file(id: &str) -> String { format!("{FOLDER}/{id}.index") }
pub(crate) fn record_path(name: &str) -> String { format!("/var/packages/{name}.json") }
/// Files read and written at the same time. Each is a few round trips to the browser.
const AT_ONCE: usize = 48;

#[derive(Default, Serialize, Deserialize)]
struct State { id: String, /** What was put in place, so that packages the user removed stay removed. */ names: BTreeSet<String> }
/// Which files there are: of each package the manifest as JSON, and its files with where their contents begin and how long they are.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Index { pub id: String, /** The time that all files show. */ pub mtime_ms: f64, /** The size of each file that holds a piece of the contents, but the last. */ pub piece: u64, pub packages: Vec<(String, Vec<(String, u64, u64)>)> }
impl Index {
    pub fn size(&self) -> u64 { self.packages.iter().flat_map(|p| &p.1).map(|f| f.1 + f.2).max().unwrap_or(0) }
    fn piece_size(&self, n: u64) -> u64 { self.piece.min(self.size() - n * self.piece) }
}

/// What a page carries besides the pieces of the contents: how large each is, and the index, compressed.
#[derive(Serialize, Deserialize)]
pub struct Head { pub pieces: Vec<u64>, pub index: Vec<u8> }

/// The index and the contents of these packages. The same input always gives the same bytes. The contents arrive in this order: shortcuts,
/// as the programs menu waits for all of them, and then the files that `when` gives the lowest number.
pub fn pack(packages: Vec<(Manifest, Vec<(String, Vec<u8>)>)>, when: &dyn Fn(&str) -> u8) -> Result<(Index, Vec<u8>)> {
    let (mut all, mut index) = (vec![], Index { piece: STORED, ..Index::default() });
    for (n, (mut m, files)) in packages.into_iter().enumerate() {
        m.files = files.iter().map(|(p, d)| (p.clone(), hash(d))).collect();
        index.packages.push((serde_json::to_string(&m).map_err(json)?, vec![]));
        all.extend(files.into_iter().map(|(p, d)| (n, p, d)));
    }
    // Files of one kind compress better next to each other.
    all.sort_by_cached_key(|(_, p, _)| (!p.contains("/share/applications/"), when(p), path::basename(p).rsplit_once('.').map(|e| e.1.to_string()), p.clone()));
    let mut data = vec![];
    for (n, p, d) in all { index.packages[n].1.push((p, data.len() as u64, d.len() as u64)); data.extend(d); }
    // The manifests contain the hash of each file.
    index.id = hash(&usi::encode(&index));
    Ok((index, data))
}

fn json(e: serde_json::Error) -> Error { Error::new(Code::EIO, e.to_string()) }
/// The name of a package, and what `pkg` keeps of it once it is installed.
pub(crate) fn record(manifest: &str) -> Result<(String, Vec<u8>)> {
    let manifest: Manifest = serde_json::from_str(manifest).map_err(json)?;
    Ok((manifest.name.clone(), serde_json::to_vec_pretty(&Installed { manifest, complete: true, previous: BTreeMap::new() }).map_err(json)?))
}
async fn state(b: &dyn Backend) -> Result<State> { Ok(read(b, STATE).await?.and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()) }
/// The programs that a folder has, if they are whole, and what of them was removed.
pub async fn present(b: &dyn Backend) -> Result<Option<(Index, BTreeSet<String>)>> {
    let id = state(b).await?.id;
    if id.is_empty() { return Ok(None); }
    let Some(index) = read(b, &index_file(&id)).await?.and_then(|i| usi::decode::<Index>(&i).ok()) else { return Ok(None) };
    if !stored(b, &index).await { return Ok(None); }
    let removed = read_paths(b, &removed_file(&id)).await?;
    Ok(Some((index, removed)))
}
/// Whether the folder has the contents. The browser writes a file as a whole or not at all.
pub async fn stored(b: &dyn Backend, index: &Index) -> bool {
    let Ok(l) = b.list(&format!("{FOLDER}/{}", index.id)).await else { return false };
    let names: BTreeSet<String> = l.into_iter().map(|e| e.0).collect();
    (0..index.size().div_ceil(index.piece)).all(|n| names.contains(&n.to_string()))
}
/// Writes the contents, except for what is there already. One piece after the other, so that others get their turn. Tells how much is done.
pub async fn store(b: &dyn Backend, index: &Index, from: &dyn Source, done: &dyn Fn(u64)) -> Result<()> {
    mkdirp(b, &format!("{FOLDER}/{}", index.id)).await?;
    for n in 0..index.size().div_ceil(index.piece) {
        let (at, len) = (piece_file(&index.id, n), index.piece_size(n));
        if !b.stat(&at).await.is_ok_and(|s| s.size == len) { b.write(&at, &from.read(n * index.piece, n * index.piece + len).await?).await?; }
        done(len);
    }
    Ok(())
}
/// Whether a folder has the programs with this id.
pub async fn is_current(b: &dyn Backend, id: &str) -> bool { present(b).await.is_ok_and(|p| p.is_some_and(|p| p.0.id == id)) }

/// Of a program that is only asked for its record.
struct Nothing;
#[async_trait::async_trait(?Send)]
impl Source for Nothing { fn ready(&self, _: u64, _: u64) -> bool { true } async fn read(&self, _: u64, _: u64) -> Result<Vec<u8>> { Err(Code::EIO.into()) } }

/// What has to happen in a folder before it shows new programs.
pub struct Plan {
    /// Files that the user removed, or whose packages.
    pub removed: BTreeSet<String>,
    names: BTreeSet<String>,
    /// Files of the folder that are in the way or left over, with their contents as they should be now and as they were put in place.
    old: Vec<(String, Option<String>, Option<String>)>,
    /// Records in the folder of packages that are among the new ones, and those of others that lose files to them.
    records: Vec<(String, Vec<u8>)>, others: Vec<(String, Installed)>,
}
/// Looks what is in the folder. Changes nothing.
pub async fn plan(real: Rc<dyn Backend>, new: &Index) -> Result<Plan> {
    let before = state(&*real).await?;
    let view = Packed::new(real.clone());
    if let Some((old, removed)) = present(&*real).await? { view.show(&old, Rc::new(Nothing), removed); }
    let mut p = Plan { removed: read_paths(&*real, EARLY).await?, names: before.names.clone(), old: vec![], records: vec![], others: vec![] };
    let (mut wanted, mut previous) = (BTreeMap::new(), BTreeMap::new());
    let mut ours = BTreeMap::new();
    for (manifest, files) in &new.packages {
        let m: Manifest = serde_json::from_str(manifest).map_err(json)?;
        let at = record_path(&m.name);
        let old: Option<Installed> = read(&view, &at).await?.and_then(|j| serde_json::from_slice(&j).ok());
        if old.is_none() && before.names.contains(&m.name) { p.removed.extend(files.iter().map(|f| f.0.clone())); p.removed.insert(at.clone()); } else { wanted.extend(m.files); }
        if let Some(i) = old { previous.extend(i.previous); previous.extend(i.manifest.files); }
        p.names.insert(m.name);
        ours.insert(at, record(manifest)?.1);
    }
    // Files may move from a package that the user has to one that comes with URE.
    for (name, _) in real.list("/var/packages").await.unwrap_or_default() {
        let at = format!("/var/packages/{name}");
        if let Some(new) = ours.remove(&at) { p.records.push((at, new)); continue; }
        let Some(mut other) = read(&*real, &at).await?.and_then(|j| serde_json::from_slice::<Installed>(&j).ok()) else { continue };
        let taken: Vec<_> = wanted.keys().filter_map(|p| { let f = other.manifest.files.remove(p); let was = other.previous.remove(p); Some((p.clone(), f.or(was)?)) }).collect();
        if !taken.is_empty() { previous.extend(taken); p.others.push((at, other)); }
    }
    // Asking the browser for each file whether it is there takes long, so this asks for folders, and only for those that are there.
    let mut there: BTreeMap<String, BTreeMap<String, NodeKind>> = [("/".to_string(), real.list("/").await?.into_iter().collect())].into();
    for path in wanted.keys().chain(previous.keys()).collect::<BTreeSet<_>>() {
        let mut at = "/".to_string();
        for part in path::dirname(path).split('/').filter(|p| !p.is_empty()) {
            if there.get(&at).and_then(|l| l.get(part)) != Some(&NodeKind::Dir) { at.clear(); break; }
            at = path::join(&at, part);
            if !there.contains_key(&at) { let l = real.list(&at).await?.into_iter().collect(); there.insert(at.clone(), l); }
        }
        if there.get(&at).and_then(|l| l.get(path::basename(path))) == Some(&NodeKind::File) { p.old.push((path.clone(), wanted.get(path).cloned(), previous.get(path).cloned())); }
    }
    Ok(p)
}
impl Plan {
    /// Nobody should open these before `carry_out` is through with them.
    pub fn busy(&self) -> BTreeSet<String> { self.old.iter().map(|o| o.0.clone()).chain(self.records.iter().map(|r| r.0.clone())).collect() }
    /// How many files `carry_out` will go through.
    pub fn len(&self) -> usize { self.old.len() }
    pub fn is_empty(&self) -> bool { self.old.is_empty() }
    /// Makes room. Can be interrupted and repeated. Tells of each file that is done.
    pub async fn carry_out(&self, b: &dyn Backend, done: &dyn Fn(&str)) -> Result<()> {
        stream::iter(&self.old).map(|(p, new, was)| async move {
            let sum = read(b, p).await?.map(|c| (hash(&c), c));
            if let Some((sum, c)) = sum {
                let (is_new, is_old) = (new.as_ref() == Some(&sum), was.as_ref() == Some(&sum));
                // Like `pkg`: what the user changed, or had there before, is kept next to the new file.
                if new.is_some() && !is_new && !is_old { b.write(&format!("{p}.yours"), &c).await?; }
                if new.is_some() || is_old { b.remove(p).await?; }
            }
            done(p);
            Ok::<_, Error>(())
        }).buffer_unordered(AT_ONCE).try_collect::<Vec<()>>().await?;
        let mut dirs = BTreeSet::new();
        for (p, ..) in &self.old { let mut d = path::dirname(p); while d != "/" && dirs.insert(d.to_string()) { d = path::dirname(d); } }
        // The deepest first.
        for d in dirs.iter().rev() { if b.list(d).await.is_ok_and(|l| l.is_empty()) { b.remove(d).await.ok(); } }
        Ok(())
    }
}
/// Notes that the folder has these programs. Their contents have to be there already.
pub async fn finish(b: &dyn Backend, index: &Index, plan: &Plan) -> Result<()> {
    mkdirp(b, FOLDER).await?; mkdirp(b, path::dirname(STATE)).await?;
    b.write(&index_file(&index.id), &usi::encode(index)).await?;
    write_paths(b, &removed_file(&index.id), &plan.removed.union(&read_paths(b, EARLY).await?).cloned().collect()).await?;
    // Should this be interrupted, the next time finds the new files as they should be.
    for (at, new) in &plan.records { b.write(at, new).await?; }
    for (at, other) in &plan.others { b.write(at, &serde_json::to_vec_pretty(other).map_err(json)?).await?; }
    b.write(STATE, &serde_json::to_vec_pretty(&State { id: index.id.clone(), names: plan.names.clone() }).map_err(json)?).await?;
    // From here on it is complete. What is left over does no harm.
    b.remove(EARLY).await.ok();
    for (at, _) in &plan.records { b.remove(at).await.ok(); }
    for (name, _) in b.list(FOLDER).await.unwrap_or_default() {
        let at = path::join(FOLDER, &name);
        if at == EARLY || name.split('.').next() == Some(&index.id) { continue; }
        for (n, _) in b.list(&at).await.unwrap_or_default() { b.remove(&path::join(&at, &n)).await.ok(); }
        b.remove(&at).await.ok();
    }
    Ok(())
}
