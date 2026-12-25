//! GNU's text and file tools, xz and bzip2, unchanged, for Linux (ADR 0061): what scripts on Linux are written for.
use crate::{Res, packages::{Files, Source, add, applet}, python::quiet, root, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// Each file's signature was checked with GNU's keyring on 2026-12-25.
const SOURCES: [Source; 11] = [
    Source { url: "https://ftp.gnu.org/gnu/grep/grep-3.12.tar.xz", sha256: "2649b27c0e90e632eadcd757be06c6e9a4f48d941de51e7c0f83ff76408a07b9" },
    Source { url: "https://ftp.gnu.org/gnu/sed/sed-4.10.tar.xz", sha256: "b8e72182b2ec96a3574e2998c47b7aaa64cc20ce000d8e9ac313cc07cecf28c7" },
    Source { url: "https://ftp.gnu.org/gnu/diffutils/diffutils-3.12.tar.xz", sha256: "7c8b7f9fc8609141fdea9cece85249d308624391ff61dedaf528fcb337727dfd" },
    Source { url: "https://ftp.gnu.org/gnu/findutils/findutils-4.11.0.tar.xz", sha256: "bfd19cb06cc71f3352d567e90284d8cdac02ac89774bbeadf0b533b0c11432fd" },
    Source { url: "https://ftp.gnu.org/gnu/gawk/gawk-5.4.2.tar.xz", sha256: "b95e4909533b5f988c6b5e5539b3b3ddf76e7d7df02ca2e5b5b7d6f62db78e6a" },
    Source { url: "https://ftp.gnu.org/gnu/tar/tar-1.35.tar.xz", sha256: "4d62ff37342ec7aed748535323930c7cf94acf71c3591882b26a7ea50f3edc16" },
    Source { url: "https://ftp.gnu.org/gnu/gzip/gzip-1.15.tar.xz", sha256: "9aa0cc780dec156b8282844833b342ab7cb08c25d2cd9a1869cdd0df31deff48" },
    Source { url: "https://ftp.gnu.org/gnu/patch/patch-2.8.1.tar.xz", sha256: "3240c7959c5347c8ed347e3c4201c0337bf4240d5cf09d68889e58eeaba30e17" },
    Source { url: "https://ftp.gnu.org/gnu/coreutils/coreutils-9.13.tar.xz", sha256: "10eecd69e248a3c78c8103acbedb28eaa40e8d411f0f2bc779ba1c016daa78f9" },
    crate::python::XZ,
    crate::python::BZIP2,
];
/// Programs that go by the name under which they are called.
const NAMES: [(&str, &str); 10] = [("awk", "gawk"), ("gunzip", "gzip"), ("zcat", "gzip"), ("unxz", "xz"), ("xzcat", "xz"), ("lzma", "xz"), ("unlzma", "xz"), ("lzcat", "xz"), ("bunzip2", "bzip2"), ("bzcat", "bzip2")];
/// What building does not need: tests, manuals, translations, other systems.
const ASIDE: [&str; 12] = ["tests", "testsuite", "test", "gnulib-tests", "po", "po4a", "doc", "man", "vms", "extension", "debug", "windows"];

/// Of such a folder, only what `configure` and `make` read remains.
fn trim(dir: &Path) -> Res {
    for e in fs::read_dir(dir)? {
        let p = e?.path(); let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if p.is_dir() { trim(&p)?; fs::remove_dir(&p).ok(); } else if !(name.starts_with("Makefile") || name == "configure" || dir.ends_with("build-aux") || [".in", ".am", ".ac", ".m4", ".mk"].iter().any(|x| name.ends_with(x))) { fs::remove_file(&p)?; }
    }
    Ok(())
}
fn walk(root: &Path, dir: &Path, all: &mut Vec<PathBuf>) -> Res {
    for e in fs::read_dir(dir)? { let p = e?.path(); if p.is_dir() { walk(root, &p, all)?; } else { all.push(p.strip_prefix(root)?.to_path_buf()); } }
    Ok(())
}
fn files() -> Res<PathBuf> {
    let (cc, libc, script) = (crate::musl::compiler()?, crate::musl::musl()?, root().join("sdk/gnu/build.sh"));
    let hashes: String = SOURCES.iter().map(|s| s.sha256).collect();
    kept("gnu", &[hashes.as_bytes(), &contents(&libc)?, &fs::read(&cc)?, &fs::read(&script)?, include_bytes!("gnu.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        let source = dir.join("source");
        fs::create_dir(&source)?;
        for s in &SOURCES { unpack(s, &source)?; }
        for e in fs::read_dir(&source)? {
            let p = e?.path();
            for d in ASIDE { let d = p.join(d); if d.is_dir() { trim(&d)?; fs::remove_dir(&d).ok(); } }
            for e in fs::read_dir(&p)? { let f = e?.path(); if f.is_file() && f.file_name().is_some_and(|n| { let n = n.to_string_lossy(); ["ChangeLog", "NEWS", "THANKS", "manual.", "sample"].iter().any(|x| n.starts_with(x)) }) { fs::remove_file(f)?; } }
            fs::remove_file(p.join("build-aux/texinfo.tex")).ok();
        }
        fs::copy(&script, source.join("build.sh"))?;
        // Files of one name compress best beside each other: these packages share GNU's portability library.
        let mut all = vec![]; walk(&source, &source, &mut all)?;
        all.sort_by(|a, b| (a.file_name(), a).cmp(&(b.file_name(), b)));
        fs::write(dir.join("order"), all.iter().map(|p| format!("{}\n", p.display())).collect::<String>())?;
        quiet(Command::new("tar").args(["--mtime=@0", "--owner=0", "--group=0", "--numeric-owner", "-I", "xz -T1 --lzma2=preset=9e,dict=64MiB", "-cf", "../source.tar.xz", "-T", "../order"]), &source)?;
        fs::remove_file(dir.join("order"))?;
        quiet(Command::new("sh").arg("build.sh").env("CC", &cc).env("JOBS", std::thread::available_parallelism()?.to_string()), &source)?;
        fs::rename(source.join("bin"), dir.join("bin"))?;
        for (from, to) in [("grep-3.12/COPYING", "COPYING"), ("xz-5.8.5/COPYING", "xz.txt"), ("bzip2-1.0.8/LICENSE", "bzip2.txt")] { fs::copy(source.join(from), dir.join(to))?; }
        Ok(fs::remove_dir_all(&source)?)
    })
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f: Files = vec![];
    add(&mut f, &dir.join("bin"), "/usr/bin", &|_| true)?;
    for (n, of) in NAMES { f.push((format!("/usr/bin/{n}"), applet(&format!("/usr/bin/{of}")))); }
    // GNU's own print a warning that they are old, which distributions leave out.
    for (n, o) in [("egrep", "-E"), ("fgrep", "-F")] { f.push((format!("/usr/bin/{n}"), format!("#!/bin/sh\nexec grep {o} \"$@\"\n").into_bytes())); }
    f.push(("/usr/src/gnu/source.tar.xz".into(), fs::read(dir.join("source.tar.xz"))?));
    for n in ["COPYING", "xz.txt", "bzip2.txt"] { f.push((format!("/usr/share/licenses/gnu/{n}"), fs::read(dir.join(n))?)); }
    Ok((Manifest {
        name: "gnu".into(), version: "2026.12".into(), title: "GNU's text and file tools".into(),
        description: "GNU coreutils 9.13, grep 3.12, sed 4.10, awk 5.4.2, diffutils 3.12, findutils 4.11.0, tar 1.35, gzip 1.15 and patch 2.8.1, which scripts on Linux are written for, with xz 5.8.5 and bzip2 1.0.8. Includes their source code in /usr/src/gnu, as their licence asks.".into(),
        license: "GPL-3.0-or-later AND 0BSD AND bzip2-1.0.6".into(), homepage: "https://www.gnu.org/software/".into(), ..Manifest::default()
    }, f))
}
