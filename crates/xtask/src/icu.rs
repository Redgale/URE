//! ICU for Linux on WebAssembly: languages, dates, sorting, time zones. Its data is one file, of which programs read what they use (sdk/icu/ure.patch).
use crate::{Res, packages::{Files, Source}, python::quiet, root, unix::{contents, kept, patch, unpack}};
use std::{fs, path::{Path, PathBuf}, process::Command};

/// The SHA-256 that GitHub gives.
const ICU: Source = Source { url: "https://github.com/unicode-org/icu/releases/download/release-79.1/icu4c-79.1-sources.tgz", sha256: "06fa63ecb521048f8082f12ad988f6b678d90cbd88aafce24cbc94902b191d99" };

/// include/, lib/, icudt79l.dat and LICENSE, made with this compiler for C++.
pub fn icu(cxx: &Path) -> Res<PathBuf> {
    let ours = root().join("sdk/icu");
    kept("icu", &[ICU.sha256.as_bytes(), &contents(&ours)?, &fs::read(cxx)?], |dir| {
        unpack(&ICU, dir)?;
        let from = dir.join("icu");
        patch(&from, "-p1", &ours.join("ure.patch"))?;
        quiet(Command::new("bash").arg(ours.join("build.sh")).arg(from.join("source")).arg(cxx).arg(dir), dir)?;
        Ok(fs::remove_dir_all(from)?)
    })
}
/// Where the libraries look for the data, and its licence for the package `name`.
pub fn data(at: &Path, name: &str) -> Res<Files> {
    Ok(vec![("/usr/share/icu/79.1/icudt79l.dat".into(), fs::read(at.join("icudt79l.dat"))?), (format!("/usr/share/licenses/{name}/ICU.txt"), fs::read(at.join("LICENSE"))?)])
}
