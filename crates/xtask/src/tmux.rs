//! tmux for tests, with libevent and ncurses, all from their unmodified sources: a server in the background, terminals inside of a terminal,
//! and sockets that pass descriptors on.
use crate::{Res, musl, packages::{Source, fetch, only_entry}, root, run, unix::kept};
use std::{fs, path::{Path, PathBuf}, process::{Command, Stdio}};

const TMUX: Source = Source { url: "https://github.com/tmux/tmux/releases/download/3.6/tmux-3.6.tar.gz", sha256: "136db80cfbfba617a103401f52874e7c64927986b65b1b700350b6058ad69607" };
const LIBEVENT: Source = Source { url: "https://github.com/libevent/libevent/releases/download/release-2.1.12-stable/libevent-2.1.12-stable.tar.gz", sha256: "92e6de1be9ec176428fd2367677e61ceffc2ee1cb119035037a27d346b0403bb" };

pub fn tmux() -> Res<PathBuf> {
    let cc = musl::compiler()?;
    // The same compiler in another copy of the project is the same.
    let compiler = fs::read_to_string(&cc)?.replace(&*root().to_string_lossy(), "");
    let made = kept("tmux", &[TMUX.sha256.as_bytes(), LIBEVENT.sha256.as_bytes(), crate::terminfo::NCURSES.sha256.as_bytes(), compiler.as_bytes()], |out| {
        let (work, parts) = (out.join("build"), out.join("parts"));
        let build = |s: &Source, options: &[&str], settings: &[(&str, String)], goals: &[&str]| -> Res<PathBuf> {
            let from = only_entry(&fetch(s)?)?; let dir = work.join(from.file_name().ok_or("no name")?);
            fs::create_dir_all(&work)?; run(Command::new("cp").arg("-a").arg(&from).arg(&dir))?;
            let mut c = Command::new("./configure");
            c.current_dir(&dir).args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl"]).args(options).stdout(Stdio::null());
            c.env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm")]).envs(settings.iter().map(|(k, v)| (k, v)));
            run(&mut c)?;
            // Not together: ncurses makes the same header for each of them.
            for goal in goals { run(Command::new("make").current_dir(&dir).args(["-j8", goal]).stdout(Stdio::null()).stderr(Stdio::null()))?; }
            Ok(dir)
        };
        let prefix = format!("--prefix={}", parts.display());
        build(&LIBEVENT, &[&prefix, "--disable-shared", "--disable-openssl", "--disable-samples", "--disable-libevent-regress"], &[], &["install"])?;
        build(&crate::terminfo::NCURSES, &[&prefix, "--enable-widec", "--without-cxx", "--without-cxx-binding", "--without-ada", "--without-manpages", "--without-progs", "--without-tests", "--without-debug", "--disable-stripping", "--with-default-terminfo-dir=/usr/share/terminfo", "--with-terminfo-dirs=/usr/share/terminfo", "--disable-db-install"], &[], &["libs", "install.libs", "install.includes"])?;
        let include = |d: &Path| format!("-I{0} -I{0}/ncursesw -D_GNU_SOURCE", d.join("include").display());
        let library = |l: &str| format!("-L{} -l{l}", parts.join("lib").display());
        let dir = build(&TMUX, &[], &[("CPPFLAGS", include(&parts)), ("PKG_CONFIG", "false".into()), ("LIBEVENT_CORE_CFLAGS", include(&parts)), ("LIBEVENT_CORE_LIBS", library("event_core")), ("LIBTINFO_CFLAGS", include(&parts)), ("LIBTINFO_LIBS", library("ncursesw"))], &["all"])?;
        fs::copy(dir.join("tmux"), out.join("tmux"))?;
        fs::remove_dir_all(&parts)?;
        Ok(fs::remove_dir_all(&work)?)
    })?;
    Ok(made.join("tmux"))
}
