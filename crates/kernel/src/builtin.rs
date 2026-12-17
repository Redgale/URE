//! Packages that come with URE, such as the C compiler. They are ordinary packages that `pkg` knows, but URE puts them in
//! place itself, directly on storage and from one compressed stream, so that only a small part is in memory at a time.
use crate::{path, root::{hash, mkdirp, read}};
use futures::stream::{self, StreamExt, TryStreamExt};
use pkg::{Installed, Manifest};
use serde::{Deserialize, Serialize};
use std::{cell::{Cell, RefCell}, collections::BTreeSet, io::Read};
use usi::{Code, Error, Result};
use vfs::Backend;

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

/// Makes the stream. The same input always gives the same bytes.
pub fn pack(packages: Vec<(Manifest, Vec<(String, Vec<u8>)>)>) -> Result<Vec<u8>> {
    let mut data = vec![];
    let packages = packages.into_iter().map(|(mut m, mut files)| {
        m.files = files.iter().map(|(p, d)| (p.clone(), hash(d))).collect();
        // Files of one kind next to each other compress better.
        files.sort_by(|(a, _), (b, _)| { let key = |p: &str| (path::basename(p).rsplit_once('.').map(|e| e.1.to_string()), p.to_string()); key(a).cmp(&key(b)) });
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

/// Puts the packages in place. Can be interrupted and repeated. `progress` gets what is done and the total.
pub async fn place(b: &dyn Backend, stream: impl Read, progress: &dyn Fn(u64, u64)) -> Result<()> {
    let mut from = Counted { from: stream, sum: sha2::Digest::new() };
    let len = u32::from_le_bytes(from.take(4)?.try_into().expect("four bytes"));
    let header: Header = usi::decode(&from.take(len as u64)?)?;
    let before = state(b).await?;
    let total: u64 = header.packages.iter().flat_map(|p| &p.1).map(|f| f.1 + PER_FILE).sum();
    let (done, from) = (Cell::new(0), RefCell::new(from));
    let mut names = before.names.clone();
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
        let mut now = Installed { manifest, complete: false, previous };
        if wanted {
            save(b, &at, &now).await?;
            for d in files.iter().map(|f| path::dirname(&f.0)).collect::<BTreeSet<_>>() { mkdirp(b, d).await?; }
        }
        let (record, from, done) = (&now, &from, &done);
        stream::iter(files).map(|(p, size)| (from.borrow_mut().take(size), p)).map(|(data, p)| async move {
            let data = data?;
            if wanted { put(b, &p, &data, record).await?; }
            done.set(done.get() + data.len() as u64 + PER_FILE);
            progress(done.get(), total);
            Ok::<_, Error>(())
        }).buffer_unordered(AT_ONCE).try_collect::<Vec<()>>().await?;
        if !wanted { continue; }
        for (p, was) in std::mem::take(&mut now.previous) { if !now.manifest.files.contains_key(&p) && read(b, &p).await?.is_some_and(|c| hash(&c) == was) { b.remove(&p).await?; } }
        now.complete = true;
        save(b, &at, &now).await?;
    }
    let sum: String = sha2::Digest::finalize(from.into_inner().sum).iter().map(|b: &u8| format!("{b:02x}")).collect();
    save(b, STATE, &State { id: sum, names }).await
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
