//! The URE folder: recognising it, installing the system into it, and upgrading it.
//! Works directly on storage, because it runs before the VFS exists.
use crate::path;
use futures::stream::{self, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use usi::{Code, Error, NodeKind, Result};
use vfs::{Backend, RECOVERED_DIR};

/// Version of the folder layout and metadata.
pub const FORMAT: u32 = 1;
const INSTALL: &str = "/.ure/install.json";
/// Which system files the user removed, until the next version.
pub(crate) const REMOVED: &str = "/.ure/removed";
const DIRS: &[&str] = &["/.ure", "/system/bin", "/usr/bin", "/usr/lib", "/usr/include", "/usr/share", "/apps", "/opt", "/tmp", "/var/tmp", "/var/cache", "/var/logs", "/var/state", "/var/state/shm",
    "/home/user/Desktop", "/home/user/Documents", "/home/user/Downloads", "/home/user/Projects", "/home/user/Pictures", "/home/user/.config/ure"];
/// Files operating systems leave in folders by themselves.
const CLUTTER: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini", ".directory"];

/// System files inside the HTML file. The `id` is another one for other contents.
#[derive(Serialize, Deserialize)]
pub struct Image { pub id: String, pub version: String, pub files: Vec<(String, Vec<u8>)> }
#[derive(Debug, PartialEq)]
pub enum Root { Empty, /** Has other contents and is not a URE folder. */ Foreign { files: usize }, Ready { id: String, version: String, image: String }, Incomplete { id: String }, Newer { format: u32 }, Damaged }
#[derive(Serialize, Deserialize)]
struct Install { format: u32, id: String, version: String, /** The id of the system files. Older versions wrote them, and none here. */ #[serde(default)] image: String, /** False while installing or upgrading. */ complete: bool, created_ms: f64, /** The time that system files show. */ #[serde(default)] system_ms: f64, /** SHA-256 of each system file. */ system: BTreeMap<String, String> }

pub(crate) fn hash(b: &[u8]) -> String { Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect() }
pub(crate) async fn read(b: &dyn Backend, p: &str) -> Result<Option<Vec<u8>>> {
    match b.open(p).await { Ok((s, f)) => Ok(Some(f.read(0, s.size).await?)), Err(e) if matches!(e.code, Code::ENOENT | Code::ENOTDIR) => Ok(None), Err(e) => Err(e) }
}
pub async fn mkdirp(b: &dyn Backend, dir: &str) -> Result<()> {
    let mut p = String::new();
    for part in dir.split('/').filter(|s| !s.is_empty()) { p = format!("{p}/{part}"); match b.mkdir(&p).await { Err(e) if e.code != Code::EEXIST => return Err(e), _ => {} } }
    Ok(())
}
/// A list of files, one on each line.
pub(crate) async fn read_paths(b: &dyn Backend, list: &str) -> Result<BTreeSet<String>> { Ok(read(b, list).await?.map(|t| String::from_utf8_lossy(&t).lines().map(String::from).collect()).unwrap_or_default()) }
pub(crate) async fn write_paths(b: &dyn Backend, list: &str, paths: &BTreeSet<String>) -> Result<()> { mkdirp(b, path::dirname(list)).await?; b.write(list, paths.iter().map(|p| format!("{p}\n")).collect::<String>().as_bytes()).await.map(|_| ()) }
async fn save(b: &dyn Backend, i: &Install) -> Result<()> { b.write(INSTALL, &serde_json::to_vec_pretty(i).map_err(|e| Error::new(Code::EIO, e.to_string()))?).await.map(|_| ()) }

pub async fn inspect(b: &dyn Backend) -> Result<Root> {
    if let Some(json) = read(b, INSTALL).await? {
        // The format is read on its own, since a newer layout may have changed everything else.
        let format = serde_json::from_slice::<serde_json::Value>(&json).ok().and_then(|v| v["format"].as_u64());
        return Ok(match (format, serde_json::from_slice::<Install>(&json)) { (Some(f), _) if f > FORMAT as u64 => Root::Newer { format: f as u32 }, (_, Ok(i)) if i.complete => Root::Ready { id: i.id, version: i.version, image: i.image }, (_, Ok(i)) => Root::Incomplete { id: i.id }, _ => Root::Damaged });
    }
    let files = b.list("/").await?.into_iter().filter(|(n, k)| !(*k == NodeKind::File && CLUTTER.contains(&n.as_str())) && n != ".ure").count();
    Ok(if files == 0 { Root::Empty } else { Root::Foreign { files } })
}

/// Makes a folder one for this system, or takes it over from another version. The system's files are not written: `Packed::show_system` shows
/// them. Where the folder has files in their places, those from an earlier URE go, after a copy in the recovered folder of the ones the user
/// edited. Can be interrupted and repeated. Returns the folder's identity.
pub async fn install(b: &dyn Backend, image: &Image, now_ms: f64, new_id: &str) -> Result<String> {
    if let Root::Newer { format } = inspect(b).await? { return Err(Error::new(Code::ENOTSUP, format!("this folder uses format {format}, from a newer version of URE"))); }
    for d in DIRS { mkdirp(b, d).await?; }
    let old = read(b, INSTALL).await?.and_then(|j| serde_json::from_slice::<Install>(&j).ok());
    let mut i = Install { format: FORMAT, id: old.as_ref().map_or(new_id.into(), |o| o.id.clone()), version: image.version.clone(), image: image.id.clone(), complete: false, created_ms: old.as_ref().map_or(now_ms, |o| o.created_ms), system_ms: now_ms, system: old.map(|o| o.system).unwrap_or_default() };
    save(b, &i).await?;
    let wanted: BTreeMap<&str, String> = image.files.iter().map(|(p, d)| (p.as_str(), hash(d))).collect();
    let mut there = vec![];
    let places: BTreeSet<&str> = wanted.keys().copied().chain(i.system.keys().map(String::as_str)).collect();
    for d in places.iter().map(|p| path::dirname(p)).collect::<BTreeSet<_>>() {
        match b.list(d).await { Ok(l) => there.extend(l.into_iter().filter(|e| e.1 == NodeKind::File).map(|e| path::join(d, &e.0)).filter(|p| places.contains(p.as_str()))), Err(e) if matches!(e.code, Code::ENOENT | Code::ENOTDIR) => {} Err(e) => return Err(e) }
    }
    let (known, wanted_now) = (&i.system, &wanted);
    stream::iter(there).map(|p| async move {
        let Some(current) = read(b, &p).await? else { return Ok(()) };
        let sum = Some(hash(&current));
        let (is_new, was) = (sum.as_ref() == wanted_now.get(p.as_str()), known.get(&p));
        // Nobody but URE puts files into its own folder. Elsewhere, one that URE did not write is the user's.
        if !is_new && was.is_none() && !path::within(&p, "/system") { return Ok(()); }
        if !is_new && sum.as_ref() != was {
            // One that is no longer part of the system stays where it is.
            if !wanted_now.contains_key(p.as_str()) { return Ok(()); }
            mkdirp(b, RECOVERED_DIR).await?;
            b.write(&format!("{RECOVERED_DIR}/{}-{}", now_ms as u64, path::basename(&p)), &current).await?;
        }
        b.remove(&p).await
    }).buffer_unordered(16).try_collect::<Vec<()>>().await?;
    b.remove(REMOVED).await.or_else(|e| if e.code == Code::ENOENT { Ok(()) } else { Err(e) })?;
    i.system = wanted.into_iter().map(|(p, h)| (p.to_string(), h)).collect();
    i.complete = true;
    save(b, &i).await?;
    Ok(i.id)
}
/// The time that system files show, and which of them the user removed.
pub async fn system(b: &dyn Backend) -> Result<(f64, BTreeSet<String>)> {
    let i = read(b, INSTALL).await?.and_then(|j| serde_json::from_slice::<Install>(&j).ok());
    Ok((i.map_or(0.0, |i| i.system_ms), read_paths(b, REMOVED).await?))
}
