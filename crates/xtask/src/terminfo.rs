//! Descriptions of terminals, which every Linux system has and every program with ncurses reads: which bytes move the cursor or set a colour.
//! From ncurses' own list, compiled by this computer's `tic`.
use crate::{Res, packages::{Files, Source, fetch}, root, run};
use pkg::Manifest;
use std::{fs, process::Command};

pub const NCURSES: Source = Source { url: "https://ftp.gnu.org/gnu/ncurses/ncurses-6.5.tar.gz", sha256: "136d91bc269a9a5785e5f9e980bc76ab57428f604ce3e5a5a90cebc767971cc6" };
/// URE's own terminal is `xterm-256color`. The others are what programs set inside of themselves (tmux, screen), or fall back to.
const NAMES: [&str; 14] = ["xterm", "xterm-color", "xterm-16color", "xterm-256color", "screen", "screen-256color", "tmux", "tmux-256color", "linux", "vt100", "vt102", "vt220", "ansi", "dumb"];

pub fn terminfo() -> Res<(Manifest, Files)> {
    let (source, out) = (fetch(&NCURSES)?.join("ncurses-6.5"), root().join("target/terminfo"));
    fs::remove_dir_all(&out).ok(); fs::create_dir_all(&out)?;
    run(Command::new("tic").args(["-x", "-e", &NAMES.join(","), "-o"]).arg(&out).arg(source.join("misc/terminfo.src")))?;
    let mut f: Files = vec![];
    for name in NAMES { let at = format!("{}/{name}", &name[..1]); f.push((format!("/usr/share/terminfo/{at}"), fs::read(out.join(&at)).map_err(|e| format!("tic made no {name}: {e}"))?)); }
    f.push(("/usr/share/licenses/terminfo/COPYING".into(), fs::read(source.join("COPYING"))?));
    Ok((Manifest {
        name: "terminfo".into(), version: "6.5".into(), title: "Terminal descriptions".into(),
        description: "What terminals understand, for programs that use ncurses.".into(),
        license: "X11-distribute-modifications-variant".into(), homepage: "https://invisible-island.net/ncurses/".into(), ..Manifest::default()
    }, f))
}

/// ncurses itself, for programs in C: its headers in `include`, `libncursesw.a` in `lib`.
pub fn ncurses() -> Res<std::path::PathBuf> {
    use std::{fs, process::{Command, Stdio}};
    let (cc, libc) = (crate::musl::compiler()?, crate::musl::musl()?);
    crate::unix::kept("ncurses", &[NCURSES.sha256.as_bytes(), &crate::unix::contents(&libc)?, &fs::read(&cc)?, crate::musl::LAST_STEPS.as_bytes()], |dir| {
        crate::unix::unpack(&NCURSES, dir)?;
        let source = dir.join("ncurses-6.5");
        crate::python::quiet(Command::new("./configure").args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl", &format!("--prefix={}", dir.display()), "--enable-widec", "--without-cxx", "--without-cxx-binding", "--without-ada", "--without-manpages", "--without-progs", "--without-tests", "--without-debug", "--disable-stripping", "--with-default-terminfo-dir=/usr/share/terminfo", "--with-terminfo-dirs=/usr/share/terminfo", "--disable-db-install"])
            .env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("STRICT_CALLS", "1")]).stdout(Stdio::null()), &source)?;
        // Not together: it makes the same header for each of them.
        for goal in ["libs", "install.libs", "install.includes"] { crate::python::quiet(Command::new("make").args(["-j8", goal]), &source)?; }
        Ok(fs::remove_dir_all(&source)?)
    })
}
