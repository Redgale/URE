//! pkgconf, which answers as pkg-config: what a program needs to be compiled and linked with a library.
use crate::{Res, packages::{Files, Source, add}, python::quiet, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{path::PathBuf, process::Command};

const PKGCONF: Source = Source { url: "https://distfiles.ariadne.space/pkgconf/pkgconf-3.0.11.tar.xz", sha256: "d0cd841bc8e55b9da888106c00dc256d05b7d1d8e5a46f4be4eb4c5125bd2dc4" };
/// Where libraries say what they need, and where the compiler looks by itself.
const TOLD: &str = "/usr/local/lib/pkgconfig:/usr/local/share/pkgconfig:/usr/lib/pkgconfig:/usr/lib/wasm32-linux-musl/pkgconfig:/usr/share/pkgconfig";

fn files() -> Res<PathBuf> {
    let (cc, libc) = (crate::musl::compiler()?, crate::musl::musl()?);
    kept("pkgconf", &[PKGCONF.sha256.as_bytes(), &contents(&libc)?, include_bytes!("pkgconf.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&PKGCONF, dir)?;
        let source = dir.join("pkgconf-3.0.11");
        quiet(Command::new("./configure").env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("CFLAGS", "-O2")])
            .args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl", "--prefix=/usr", "--disable-shared", "--enable-static"])
            .args([format!("--with-pkg-config-dir={TOLD}"), "--with-system-libdir=/usr/lib:/usr/lib/wasm32-linux-musl".into(), "--with-system-includedir=/usr/include:/usr/include/wasm32-linux-musl".into()]), &source)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)), &source)?;
        quiet(Command::new("make").arg(format!("DESTDIR={}", dir.display())).arg("install"), &source)?;
        std::fs::copy(source.join("COPYING"), dir.join("COPYING"))?;
        Ok(std::fs::remove_dir_all(&source)?)
    })
}
pub fn pkgconf() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    f.push(("/usr/bin/pkgconf".into(), std::fs::read(dir.join("usr/bin/pkgconf"))?));
    f.push(("/usr/bin/pkg-config".into(), crate::packages::applet("/usr/bin/pkgconf")));
    // PKG_CHECK_MODULES, for projects that make their configure themselves.
    add(&mut f, &dir.join("usr/share/aclocal"), "/usr/share/aclocal", &|_| true)?;
    f.push(("/usr/share/licenses/pkgconf/COPYING".into(), std::fs::read(dir.join("COPYING"))?));
    Ok((Manifest {
        name: "pkgconf".into(), version: "3.0.11".into(), title: "pkg-config".into(),
        description: "Says what programs need to be compiled and linked with a library: cc program.c $(pkg-config --cflags --libs library).".into(),
        license: "ISC".into(), homepage: "https://github.com/pkgconf/pkgconf".into(), ..Manifest::default()
    }, f))
}
