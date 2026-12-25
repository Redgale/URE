//! `.urepkg`: a ZIP file with `manifest.json` and the files to install under `files/`. See ADR 0006.
//! Nothing in a package runs while it is installed, and packages can only add files below /usr, /opt and /apps.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, fs, io::{Cursor, Read, Seek, Write}, path::{Path, PathBuf}};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const FORMAT: u32 = 1;
const PLACES: [&str; 3] = ["/usr/", "/opt/", "/apps/"];
/// Where installed packages are recorded.
const RECORDS: &str = "/var/packages";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Lower-case letters, digits, `-` and `.`.
    pub name: String,
    pub version: String, pub title: String, pub description: String,
    /// SPDX expression.
    pub license: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    /// Absolute path -> SHA-256.
    pub files: BTreeMap<String, String>,
}
impl Default for Manifest { fn default() -> Self { Manifest { format: FORMAT, name: String::new(), version: String::new(), title: String::new(), description: String::new(), license: String::new(), homepage: String::new(), files: BTreeMap::new() } } }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub manifest: Manifest,
    /// False while files are being copied.
    pub complete: bool,
    /// Files of the version being replaced, until that is done.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub previous: BTreeMap<String, String>,
}
impl Installed { fn owns(&self, path: &str) -> bool { self.manifest.files.contains_key(path) || self.previous.contains_key(path) } }

type Result<T> = std::result::Result<T, String>;
/// How much of a package is unpacked only once.
const KEPT_MAX: usize = 192 << 20;
pub fn hash(b: &[u8]) -> String { Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect() }
fn zip_error(e: zip::result::ZipError) -> String { format!("this is not a usable package: {e}") }

fn valid_path(p: &str) -> bool { PLACES.iter().any(|d| p.starts_with(d)) && !p.contains(['\\', '\0']) && p[1..].split('/').all(|s| !matches!(s, "" | "." | "..")) }
impl Manifest {
    fn validate(&self) -> Result<()> {
        if self.format > FORMAT { return Err("this package needs a newer version of URE".into()); }
        let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.');
        if self.name.is_empty() || self.name.starts_with(['.', '-']) || !self.name.chars().all(ok) { return Err(format!("{:?} is not a valid package name", self.name)); }
        match self.files.keys().find(|p| !valid_path(p)) { Some(p) => Err(format!("the package wants to write {p}, which is outside {}", PLACES.map(|p| p.trim_end_matches('/')).join(", "))), None => Ok(()) }
    }
}
pub fn read_manifest<R: Read + Seek>(package: R) -> Result<Manifest> { manifest(&mut ZipArchive::new(package).map_err(zip_error)?) }
fn manifest<R: Read + Seek>(z: &mut ZipArchive<R>) -> Result<Manifest> {
    let m: Manifest = serde_json::from_reader(z.by_name("manifest.json").map_err(zip_error)?).map_err(|e| format!("the package's manifest is damaged: {e}"))?;
    m.validate()?;
    Ok(m)
}
fn contents<R: Read + Seek>(z: &mut ZipArchive<R>, path: &str) -> Result<Vec<u8>> {
    let mut f = z.by_name(&format!("files{path}")).map_err(|_| format!("the package is damaged: {path} is missing"))?;
    // The size only helps: a wrong one is no reason to fail, or to take much memory.
    let mut b = Vec::with_capacity(f.size().min(KEPT_MAX as u64) as usize);
    f.read_to_end(&mut b).map_err(|e| format!("the package is damaged: {path}: {e}"))?;
    Ok(b)
}

/// Makes a package. The same input always gives the same bytes.
pub fn pack(mut m: Manifest, mut files: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>> {
    files.sort();
    m.files = files.iter().map(|(p, d)| (p.clone(), hash(d))).collect();
    m.validate()?;
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(9)).last_modified_time(zip::DateTime::default());
    let fail = |e: std::io::Error| e.to_string();
    z.start_file("manifest.json", options).map_err(zip_error)?;
    z.write_all(&serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?).map_err(fail)?;
    for (p, d) in &files { z.start_file(format!("files{p}"), options).map_err(zip_error)?; z.write_all(d).map_err(fail)?; }
    Ok(z.finish().map_err(zip_error)?.into_inner())
}

/// The packages of one URE root.
pub struct Store { root: PathBuf }
impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Store { Store { root: root.into() } }
    fn disk(&self, path: &str) -> PathBuf { self.root.join(path.trim_start_matches('/')) }
    fn record(&self, name: &str) -> PathBuf { self.disk(RECORDS).join(format!("{name}.json")) }
    fn write(&self, path: &Path, data: &[u8]) -> Result<()> {
        let fail = |e: std::io::Error| format!("{}: {e}", path.display());
        if let Some(d) = path.parent() { fs::create_dir_all(d).map_err(fail)?; }
        fs::write(path, data).map_err(fail)
    }
    fn save(&self, i: &Installed) -> Result<()> { self.write(&self.record(&i.manifest.name), &serde_json::to_vec_pretty(i).map_err(|e| e.to_string())?) }
    pub fn list(&self) -> Result<Vec<Installed>> {
        let Ok(dir) = fs::read_dir(self.disk(RECORDS)) else { return Ok(vec![]) };
        let mut all = vec![];
        for f in dir.filter_map(|f| Some(f.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let b = fs::read(&f).map_err(|e| e.to_string())?;
            all.push(serde_json::from_slice::<Installed>(&b).map_err(|e| format!("{} is damaged: {e}", f.display()))?);
        }
        all.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        Ok(all)
    }
    pub fn find(&self, name: &str) -> Result<Installed> { self.list()?.into_iter().find(|i| i.manifest.name == name).ok_or_else(|| format!("{name} is not installed")) }

    /// Installs, upgrades or repairs. Checks everything before it writes anything. `progress` gets files done and in total.
    pub fn install<R: Read + Seek>(&self, package: R, progress: &mut dyn FnMut(usize, usize)) -> Result<Manifest> {
        let mut z = ZipArchive::new(package).map_err(zip_error)?;
        let m = manifest(&mut z)?;
        if let Some(extra) = z.file_names().map(|n| n.map_or("an unreadable name".into(), |n| n.into_owned())).find(|n| n != "manifest.json" && !n.ends_with('/') && !n.strip_prefix("files").is_some_and(|p| m.files.contains_key(p))) { return Err(format!("the package is damaged: {extra} is not listed in its manifest")); }
        // What was unpacked to check it is kept to be written, as far as that is not too much.
        let (mut ready, mut room) = (BTreeMap::new(), KEPT_MAX);
        for (p, sum) in &m.files {
            let b = contents(&mut z, p)?;
            if hash(&b) != *sum { return Err(format!("the package is damaged: {p} has the wrong contents")); }
            if b.len() <= room { room -= b.len(); ready.insert(p.clone(), b); }
        }

        let all = self.list()?;
        let (mine, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|i| i.manifest.name == m.name);
        let mine = mine.into_iter().next();
        // Each question about a file goes through the whole system, and there are thousands.
        let (mut absent, mut folders) = (BTreeSet::new(), BTreeSet::new());
        for p in m.files.keys() {
            if let Some(o) = others.iter().find(|o| o.owns(p)) { return Err(format!("{p} already belongs to {}", o.manifest.name)); }
            if mine.as_ref().is_some_and(|i| i.owns(p)) { continue; }
            if self.disk(p).exists() { return Err(format!("{p} already exists and belongs to no package")); }
            absent.insert(p.clone());
        }
        let previous = mine.map(|i| { let mut f = i.previous; f.extend(i.manifest.files); f }).unwrap_or_default();
        let mut now = Installed { manifest: m, complete: false, previous };
        self.save(&now)?;
        let total = now.manifest.files.len();
        for (done, (p, sum)) in now.manifest.files.iter().enumerate() {
            let at = self.disk(p);
            let current = if absent.contains(p) { None } else { fs::read(&at).ok().map(|b| hash(&b)) };
            if current.as_ref() != Some(sum) {
                // The user's own changes are kept next to the new file.
                if let Some(c) = &current && now.previous.get(p).is_some_and(|was| was != c) { fs::rename(&at, format!("{}.yours", at.display())).map_err(|e| format!("{p}: {e}"))?; }
                let data = match ready.remove(p) { Some(b) => b, None => contents(&mut z, p)? };
                if at.parent().is_none_or(|d| folders.insert(d.to_path_buf())) { self.write(&at, &data)?; } else { fs::write(&at, data).map_err(|e| format!("{p}: {e}"))?; }
            }
            progress(done + 1, total);
        }
        let gone = std::mem::take(&mut now.previous).into_iter().filter(|(p, _)| !now.manifest.files.contains_key(p)).collect();
        self.delete(&gone)?;
        now.complete = true;
        self.save(&now)?;
        Ok(now.manifest)
    }
    /// Deletes unchanged files and directories left empty. Returns the files that were changed, which stay.
    fn delete(&self, files: &BTreeMap<String, String>) -> Result<Vec<String>> {
        let (mut kept, mut dirs) = (vec![], BTreeSet::new());
        for (p, sum) in files {
            let at = self.disk(p);
            match fs::read(&at) { Ok(b) if hash(&b) == *sum => fs::remove_file(&at).map_err(|e| format!("{p}: {e}"))?, Ok(_) => kept.push(p.clone()), Err(_) => {} }
            let mut d = p.as_str();
            // Never the shared directories themselves, such as /usr/bin.
            while let Some((parent, _)) = d.rsplit_once('/') && parent.matches('/').count() > if parent.starts_with("/usr/") { 2 } else { 1 } { dirs.insert(parent.to_string()); d = parent; }
        }
        // Deepest first. Fails for directories that still hold something, which is intended.
        for d in dirs.iter().rev() { fs::remove_dir(self.disk(d)).ok(); }
        Ok(kept)
    }
    pub fn remove(&self, name: &str) -> Result<Vec<String>> {
        let i = self.find(name)?;
        let mut files = i.previous; files.extend(i.manifest.files);
        let kept = self.delete(&files)?;
        fs::remove_file(self.record(name)).map_err(|e| e.to_string())?;
        Ok(kept)
    }
    /// Compares the files on disk with the package. Returns one line per problem.
    pub fn check(&self, name: &str) -> Result<Vec<String>> {
        Ok(self.find(name)?.manifest.files.iter().filter_map(|(p, sum)| match fs::read(self.disk(p)) { Ok(b) if hash(&b) == *sum => None, Ok(_) => Some(format!("{p} was changed")), Err(_) => Some(format!("{p} is missing")) }).collect())
    }
}
