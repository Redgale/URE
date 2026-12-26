//! GNU gettext's tools, unchanged, for Linux: the builds of many programs turn their translations into files with `msgfmt`. The functions
//! that programs call are in the C library.
use crate::{Res, packages::{Files, Source, add, download}, python::quiet, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::PathBuf, process::Command};

/// Signed by its maintainer, Bruno Haible (E0FF BD97 5397 F77A 32AB 76EC B630 1D9E 1BBE AC08), whose key is in GNU's keyring.
const GETTEXT: Source = Source { url: "https://ftp.gnu.org/gnu/gettext/gettext-1.0.tar.xz", sha256: "71132a3fb71e68245b8f2ac4e9e97137d3e5c02f415636eb508ae607bc01add7" };
const OPTIONS: [&str; 22] = ["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl", "--prefix=/usr", "--disable-shared", "--enable-static", "--disable-java", "--disable-native-java", "--disable-csharp", "--disable-d", "--disable-go", "--disable-modula2",
    "--disable-libasprintf", "--disable-openmp", "--disable-curses", "--disable-acl", "--disable-nls", "--disable-rpath", "--without-emacs", "--without-git", "--without-selinux", "--with-included-libunistring", "--with-included-libxml"];
fn built() -> Res<PathBuf> {
    let (cc, cxx, libc) = (crate::musl::compiler()?, crate::musl::compiler_cxx()?, crate::musl::musl()?);
    kept("gettext", &[GETTEXT.sha256.as_bytes(), OPTIONS.concat().as_bytes(), &contents(&libc)?, &fs::read(&cc)?, crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&GETTEXT, dir)?;
        let (source, build) = (dir.join("gettext-1.0"), dir.join("building"));
        fs::create_dir(&build)?;
        quiet(Command::new(source.join("configure")).args(OPTIONS).env("CC", &cc).env("CXX", &cxx).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").env("NM", "llvm-nm").env("STRIP", "llvm-strip").env("CFLAGS", "-O2").env("LDFLAGS", "-Wl,--strip-all"), &build)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)), &build)?;
        quiet(Command::new("make").arg("install").arg(format!("DESTDIR={}", dir.join("out").display())), &build)?;
        fs::copy(source.join("COPYING"), dir.join("COPYING"))?;
        for d in [source, build] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = built()?;
    let mut f = Files::new();
    add(&mut f, &dir.join("out"), "", &|p| !["usr/share/doc/", "usr/share/man/", "usr/share/info/", "usr/lib/", "usr/include/"].iter().any(|u| p.starts_with(u)))?;
    f.push(("/usr/share/licenses/gettext/COPYING".into(), fs::read(dir.join("COPYING"))?));
    f.push(("/usr/src/gettext/gettext-1.0.tar.xz".into(), fs::read(download(GETTEXT.url, GETTEXT.sha256)?)?));
    f.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((Manifest {
        name: "gettext".into(), version: "1.0".into(), title: "GNU gettext".into(),
        description: "The tools for translations of programs: msgfmt, msgmerge, xgettext, autopoint and others, which many builds call. Includes its source code in /usr/src/gettext, as its licence asks.".into(),
        license: "GPL-3.0-or-later AND LGPL-2.1-or-later".into(), homepage: "https://www.gnu.org/software/gettext/".into(), ..Manifest::default()
    }, f))
}
