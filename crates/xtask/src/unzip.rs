//! unzip, from libarchive: many build scripts and package managers call it.
use crate::{Res, packages::{Files, Source, applet}, python::quiet, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::PathBuf, process::Command};

/// The SHA-256 that GitHub gives beside it.
const LIBARCHIVE: Source = Source { url: "https://github.com/libarchive/libarchive/releases/download/v3.8.12/libarchive-3.8.12.tar.xz", sha256: "eee4c0cd98fd69ca77fa1d8aaca8fc5ecbb93551f3f577ab4fa81cee86faa950" };
/// Only what an archive of this kind needs.
const WITHOUT: [&str; 18] = ["--disable-shared", "--disable-bsdtar", "--disable-bsdcat", "--disable-bsdcpio", "--disable-acl", "--disable-xattr", "--without-bz2lib", "--without-lzma", "--without-zstd", "--without-lz4", "--without-libb2", "--without-iconv",
    "--without-openssl", "--without-xml2", "--without-expat", "--without-mbedtls", "--without-nettle", "--without-lzo2"];

fn files() -> Res<PathBuf> {
    let (cc, libc) = (crate::musl::compiler()?, crate::musl::musl()?);
    let zlib = crate::ruby::libraries(&cc)?;
    kept("unzip", &[LIBARCHIVE.sha256.as_bytes(), &contents(&libc)?, include_bytes!("unzip.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&LIBARCHIVE, dir)?;
        let source = dir.join("libarchive-3.8.12");
        quiet(Command::new("./configure").env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("CFLAGS", "-O2"), ("STRICT_CALLS", "1"), ("PROBES_ONLY_LINK", "1")])
            .env("CPPFLAGS", format!("-I{}/include", zlib.display())).env("LDFLAGS", format!("-L{}/lib", zlib.display()))
            .args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl", "--prefix=/usr", "--enable-bsdunzip=static"]).args(WITHOUT), &source)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)).arg("bsdunzip").env("STRICT_CALLS", "1"), &source)?;
        for n in ["bsdunzip", "COPYING"] { fs::copy(source.join(n), dir.join(n))?; }
        Ok(fs::remove_dir_all(&source)?)
    })
}
pub fn unzip() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let f = vec![("/usr/bin/unzip".into(), fs::read(dir.join("bsdunzip"))?), ("/usr/bin/zipinfo".into(), applet("/usr/bin/unzip")), ("/usr/share/licenses/unzip/COPYING".into(), fs::read(dir.join("COPYING"))?)];
    Ok((Manifest {
        name: "unzip".into(), version: "3.8.12".into(), title: "unzip".into(),
        description: "Lists and unpacks ZIP archives. From libarchive, with the options of Info-ZIP's unzip.".into(),
        license: "BSD-2-Clause".into(), homepage: "https://www.libarchive.org".into(), ..Manifest::default()
    }, f))
}
