//! The URE folder: recognising it, installing the system into it, and upgrading it.
//! Works directly on storage, because it runs before the VFS exists.
use crate::path;
use futures::stream::{self, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use usi::{Code, Error, NodeKind, Result};
use vfs::{Backend, RECOVERED_DIR};

/// Version of the folder layout and metadata.
pub const FORMAT: u32 = 1;
const INSTALL: &str = "/.ure/install.json";
const DIRS: &[&str] = &["/.ure", "/system/bin", "/usr/bin", "/usr/lib", "/usr/include", "/usr/share", "/apps", "/opt", "/tmp", "/var/tmp", "/var/cache", "/var/logs", "/var/state", "/var/state/shm",
    "/home/user/Desktop", "/home/user/Documents", "/home/user/Downloads", "/home/user/Projects", "/home/user/Pictures", "/home/user/.config/ure"];
/// Files operating systems leave in folders by themselves.
const CLUTTER: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini", ".directory"];

/// System files shipped inside the HTML file.
#[derive(Serialize, Deserialize)]
pub struct Image { pub version: String, pub files: Vec<(String, Vec<u8>)> }
#[derive(Debug, PartialEq)]
pub enum Root { Empty, /** Has other contents and is not a URE folder. */ Foreign { files: usize }, Ready { id: String, version: String }, Incomplete { id: String }, Newer { format: u32 }, Damaged }
#[derive(Serialize, Deserialize)]
struct Install { format: u32, id: String, version: String, /** False while installing or upgrading. */ complete: bool, created_ms: f64, /** SHA-256 of each system file as installed. */ system: BTreeMap<String, String> }

pub(crate) fn hash(b: &[u8]) -> String { Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect() }
pub(crate) async fn read(b: &dyn Backend, p: &str) -> Result<Option<Vec<u8>>> {
    match b.open(p).await { Ok((s, f)) => Ok(Some(f.read(0, s.size).await?)), Err(e) if matches!(e.code, Code::ENOENT | Code::ENOTDIR) => Ok(None), Err(e) => Err(e) }
}
pub(crate) async fn mkdirp(b: &dyn Backend, dir: &str) -> Result<()> {
    let mut p = String::new();
    for part in dir.split('/').filter(|s| !s.is_empty()) { p = format!("{p}/{part}"); match b.mkdir(&p).await { Err(e) if e.code != Code::EEXIST => return Err(e), _ => {} } }
    Ok(())
}
async fn save(b: &dyn Backend, i: &Install) -> Result<()> { b.write(INSTALL, &serde_json::to_vec_pretty(i).map_err(|e| Error::new(Code::EIO, e.to_string()))?).await.map(|_| ()) }

pub async fn inspect(b: &dyn Backend) -> Result<Root> {
    if let Some(json) = read(b, INSTALL).await? {
        // The format is read on its own, since a newer layout may have changed everything else.
        let format = serde_json::from_slice::<serde_json::Value>(&json).ok().and_then(|v| v["format"].as_u64());
        return Ok(match (format, serde_json::from_slice::<Install>(&json)) { (Some(f), _) if f > FORMAT as u64 => Root::Newer { format: f as u32 }, (_, Ok(i)) if i.complete => Root::Ready { id: i.id, version: i.version }, (_, Ok(i)) => Root::Incomplete { id: i.id }, _ => Root::Damaged });
    }
    let files = b.list("/").await?.into_iter().filter(|(n, k)| !(*k == NodeKind::File && CLUTTER.contains(&n.as_str())) && n != ".ure").count();
    Ok(if files == 0 { Root::Empty } else { Root::Foreign { files } })
}

/// Installs, repairs or upgrades. Only touches system files and missing directories; a system file the user edited is kept
/// in the recovered folder. Can be interrupted and repeated. Returns the folder's identity.
pub async fn install(b: &dyn Backend, image: &Image, now_ms: f64, new_id: &str) -> Result<String> {
    if let Root::Newer { format } = inspect(b).await? { return Err(Error::new(Code::ENOTSUP, format!("this folder uses format {format}, from a newer version of URE"))); }
    for d in DIRS { mkdirp(b, d).await?; }
    let old = read(b, INSTALL).await?.and_then(|j| serde_json::from_slice::<Install>(&j).ok());
    let mut i = Install { format: FORMAT, id: old.as_ref().map_or(new_id.into(), |o| o.id.clone()), version: image.version.clone(), complete: false, created_ms: old.as_ref().map_or(now_ms, |o| o.created_ms), system: old.map(|o| o.system).unwrap_or_default() };
    save(b, &i).await?;
    let wanted: BTreeMap<&str, (String, &[u8])> = image.files.iter().map(|(p, d)| (p.as_str(), (hash(d), d.as_slice()))).collect();
    let dirs: std::collections::BTreeSet<&str> = wanted.keys().map(|p| path::dirname(p)).collect();
    for d in dirs { mkdirp(b, d).await?; }
    let installed = &i.system;
    stream::iter(&wanted).map(|(p, (new, data))| async move {
        let current = read(b, p).await?;
        let sum = current.as_deref().map(hash);
        if sum.as_ref() == Some(new) { return Ok(()); }
        if let (Some(c), Some(s)) = (&current, &sum) && installed.get(*p).is_some_and(|was| was != s) { mkdirp(b, RECOVERED_DIR).await?; b.write(&format!("{RECOVERED_DIR}/{}-{}", now_ms as u64, path::basename(p)), c).await?; }
        b.write(p, data).await.map(|_| ())
    }).buffer_unordered(16).try_collect::<Vec<()>>().await?;
    for (p, was) in installed.iter().filter(|(p, _)| !wanted.contains_key(p.as_str())) { if read(b, p).await?.is_some_and(|c| hash(&c) == *was) { b.remove(p).await?; } }
    i.system = wanted.iter().map(|(p, (h, _))| (p.to_string(), h.clone())).collect();
    i.complete = true;
    save(b, &i).await?;
    Ok(i.id)
}
