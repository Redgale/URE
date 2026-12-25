//! GNU nano and less, unchanged, for Linux (ADR 0032): an editor that says which keys it knows, and the program that others show long texts with, as git does.
use crate::{Res, packages::{Files, Source, applet}, python::quiet, terminfo::ncurses, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::PathBuf, process::Command};

/// The signatures of their authors were checked.
const NANO: Source = Source { url: "https://ftp.gnu.org/gnu/nano/nano-9.4.tar.xz", sha256: "f3b688f50d7458cd6cfcea1200a8dad7405fe92da7036200eb7ecf42480c99be" };
const LESS: Source = Source { url: "https://ftp.gnu.org/gnu/less/less-710.tar.gz", sha256: "d1008fb78dcae1323ddab664bcb352a61f022b1b131bd8018548e021d975ec7a" };

fn files() -> Res<PathBuf> {
    let (cc, libc, curses) = (crate::musl::compiler()?, crate::musl::musl()?, ncurses()?);
    kept("nano", &[NANO.sha256.as_bytes(), LESS.sha256.as_bytes(), &contents(&libc)?, &fs::read(&cc)?, curses.as_os_str().as_encoded_bytes(), include_bytes!("nano.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        for (s, name, options, programs) in [(&NANO, "nano-9.4", &["--disable-nls", "--sysconfdir=/etc", "--enable-utf8"][..], &["src/nano"][..]), (&LESS, "less-710", &["--with-regex=posix", "--sysconfdir=/etc"], &["less", "lessecho"])] {
            unpack(s, dir)?;
            let source = dir.join(name);
            for d in ["po", "doc", "Build", "lesstest"] { if d != "doc" || name.starts_with("less") { fs::remove_dir_all(source.join(d)).ok(); } }
            quiet(Command::new("tar").args(["--mtime=@0", "--owner=0", "--group=0", "--numeric-owner", "--sort=name", "-I", "xz -T1 -9e", "-cf"]).arg(format!("{name}.tar.xz")).arg(name), dir)?;
            fs::remove_dir_all(&source)?; unpack(s, dir)?;
            quiet(Command::new("./configure").args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl", "--prefix=/usr"]).args(options)
                .env("CC", &cc).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").env("PKG_CONFIG", "false").env("CFLAGS", "-O2").env("STRICT_CALLS", "1")
                .env("CPPFLAGS", format!("-I{0}/include -I{0}/include/ncursesw -D_GNU_SOURCE", curses.display())).env("LDFLAGS", format!("-L{}/lib -Wl,--strip-all", curses.display()))
                .env("NCURSESW_CFLAGS", format!("-I{}/include/ncursesw", curses.display())).env("NCURSESW_LIBS", "-lncursesw").env("gl_cv_func_strcasecmp_works", "yes"), &source)?;
            let mut make = Command::new("make"); make.arg("-j8");
            if name.starts_with("nano") { quiet(Command::new("make").args(["-j8", "-C", "lib"]), &source)?; make.args(["-C", "src", "nano"]); }
            quiet(&mut make, &source)?;
            for p in programs { let p = source.join(p); fs::copy(&p, dir.join(p.file_name().ok_or("no name")?))?; }
            fs::copy(source.join("COPYING"), dir.join(format!("{name}.txt")))?;
            if name.starts_with("nano") { fs::create_dir(dir.join("syntax"))?; for e in fs::read_dir(source.join("syntax"))? { let p = e?.path(); if p.extension().is_some_and(|e| e == "nanorc") { fs::copy(&p, dir.join("syntax").join(p.file_name().ok_or("no name")?))?; } } }
            else { fs::copy(source.join("LICENSE"), dir.join("less-licence.txt"))?; }
            fs::remove_dir_all(&source)?;
        }
        Ok(())
    })
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    for n in ["nano", "less", "lessecho"] { f.push((format!("/usr/bin/{n}"), fs::read(dir.join(n))?)); }
    // Distributions have it by this name too: programs that ask for "the" pager or editor.
    f.push(("/usr/bin/pager".into(), applet("/usr/bin/less")));
    f.push(("/usr/bin/editor".into(), applet("/usr/bin/nano")));
    crate::packages::add(&mut f, &dir.join("syntax"), "/usr/share/nano", &|_| true)?;
    for n in ["nano-9.4", "less-710"] { f.push((format!("/usr/src/nano/{n}.tar.xz"), fs::read(dir.join(format!("{n}.tar.xz")))?)); f.push((format!("/usr/share/licenses/nano/{n}.txt"), fs::read(dir.join(format!("{n}.txt")))?)); }
    f.push(("/usr/share/licenses/nano/less-licence.txt".into(), fs::read(dir.join("less-licence.txt"))?));
    Ok((Manifest {
        name: "nano".into(), version: "9.4".into(), title: "nano and less".into(),
        description: "GNU nano 9.4, an editor for the terminal that shows its keys, and less 710, which shows long texts page by page. Includes their source code in /usr/src/nano.".into(),
        license: "GPL-3.0-or-later".into(), homepage: "https://www.nano-editor.org".into(), ..Manifest::default()
    }, f))
}
