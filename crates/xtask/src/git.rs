//! Git, unchanged, for Linux (ADR 0032), with libcurl for repositories on servers. Git is under version 2 of the GPL only, which does not go
//! together with the licence of OpenSSL 3. So its libcurl uses Mbed TLS, which may be had under the GPL too.
use crate::{Res, packages::{Files, Source, add, applet}, python::quiet, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// Its sum was compared with the signed list of kernel.org.
const GIT: Source = Source { url: "https://www.kernel.org/pub/software/scm/git/git-2.56.1.tar.xz", sha256: "f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f" };
const MBEDTLS: Source = Source { url: "https://github.com/Mbed-TLS/mbedtls/releases/download/mbedtls-4.1.2/mbedtls-4.1.2.tar.bz2", sha256: "392215e5e4846df04e2f4c4516079303bd73edde837d8f3e68fb4d4d7ddf0126" };
/// Folders that are not needed to build it.
const ASIDE: [&str; 7] = ["Documentation/RelNotes", "po", "gitk-git", "git-gui", "ci", "subprojects", ".github"];
/// Scripts in Perl or Python that `make` replaces by a message that they are missing, and what needs a graphical browser of the computer.
const WITHOUT: [&str; 11] = ["git-archimport", "git-cvsexportcommit", "git-cvsimport", "git-cvsserver", "git-instaweb", "git-p4", "git-send-email", "git-svn", "git-web--browse", "git-gui", "gitk"];

/// zlib, Mbed TLS and libcurl.
fn libraries(cc: &Path) -> Res<PathBuf> {
    let others = crate::php::libraries(cc)?;
    kept("git-libraries", &[MBEDTLS.sha256.as_bytes(), crate::php::CURL.sha256.as_bytes(), others.as_os_str().as_encoded_bytes(), include_bytes!("git.rs")], |dir| {
        for d in ["include", "lib"] { fs::create_dir(dir.join(d))?; }
        for f in ["include/zlib.h", "include/zconf.h", "lib/libz.a"] { fs::copy(others.join(f), dir.join(f))?; }
        let (at, jobs) = (dir.display().to_string(), format!("-j{}", std::thread::available_parallelism()?));
        let run = |c: &mut Command, in_: &Path| quiet(c.env("CC", cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("CFLAGS", "-O2"), ("STRICT_CALLS", "1"), ("PROBES_ONLY_LINK", "1"), ("PKG_CONFIG", "false")]), in_);
        for s in [&MBEDTLS, &crate::php::CURL] { unpack(s, dir)?; }
        let (tls, curl) = (dir.join("mbedtls-4.1.2"), dir.join("curl-8.24.0"));
        let made = tls.join("made"); fs::create_dir(&made)?;
        run(Command::new("cmake").arg("..").args(["-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_SYSTEM_NAME=Linux", "-DCMAKE_SYSTEM_PROCESSOR=wasm32", "-DCMAKE_AR=/usr/bin/llvm-ar", "-DCMAKE_RANLIB=/usr/bin/llvm-ranlib", "-DCMAKE_INSTALL_LIBDIR=lib", "-DENABLE_PROGRAMS=OFF", "-DENABLE_TESTING=OFF", "-DGEN_FILES=OFF"]).arg(format!("-DCMAKE_INSTALL_PREFIX={at}")), &made)?;
        for goal in ["all", "install"] { run(Command::new("make").args([&*jobs, goal]), &made)?; }
        run(Command::new("./configure").args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-linux-musl", "--disable-shared", "--without-libpsl", "--without-brotli", "--without-zstd", "--without-nghttp2", "--without-libidn2", "--without-libssh2", "--disable-ldap", "--disable-manual", "--disable-docs", "--with-ca-bundle=/etc/ssl/certs/ca-certificates.crt"])
            .args(["prefix", "with-mbedtls", "with-zlib"].map(|o| format!("--{o}={at}"))), &curl)?;
        for goal in ["all", "install"] { run(Command::new("make").args([&*jobs, goal]), &curl)?; }
        for (from, name) in [(tls.join("LICENSE"), "mbedtls.txt"), (curl.join("COPYING"), "curl.txt"), (others.join("licenses/zlib.txt"), "zlib.txt")] { fs::copy(from, dir.join(name))?; }
        for d in [tls, curl] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}
const LICENCES: [&str; 3] = ["mbedtls.txt", "curl.txt", "zlib.txt"];
fn files() -> Res<PathBuf> {
    let (cc, libc) = (crate::musl::compiler()?, crate::musl::musl()?);
    let libraries = libraries(&cc)?;
    kept("git", &[GIT.sha256.as_bytes(), &contents(&libc)?, &fs::read(&cc)?, libraries.as_os_str().as_encoded_bytes(), include_bytes!("git.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&GIT, dir)?;
        let source = dir.join("git-2.56.1");
        for e in fs::read_dir(source.join("contrib"))? { let p = e?.path(); if p.is_dir() && !p.ends_with("completion") { fs::remove_dir_all(p)?; } }
        for d in ASIDE { fs::remove_dir_all(source.join(d)).ok(); }
        // Its tests are most of what is left. `make` reads a few of the names there.
        for e in fs::read_dir(source.join("t"))? { let p = e?.path(); if p.file_name().is_some_and(|n| { let n = n.to_string_lossy(); n.starts_with('t') && n[1..].starts_with(|c: char| c.is_ascii_digit()) }) { if p.is_dir() { fs::remove_dir_all(p)?; } else { fs::remove_file(p)?; } } }
        quiet(Command::new("tar").args(["--mtime=@0", "--owner=0", "--group=0", "--numeric-owner", "--sort=name", "-I", "xz -T1 -9e", "-cf", "source.tar.xz", "git-2.56.1"]), dir)?;
        let mut make = Command::new("make");
        make.arg(format!("-j{}", std::thread::available_parallelism()?)).args(["uname_S=Linux", "uname_M=wasm32", "uname_O=GNU/Linux", "uname_R=6.18", "HOST_CPU=wasm32", "prefix=/usr", "gitexecdir=/usr/libexec/git-core", "sysconfdir=/etc", "AR=llvm-ar", "CURL_CONFIG=false", "CURL_LDFLAGS=-lcurl -lmbedtls -lmbedx509 -ltfpsacrypto -lz"])
            .args([format!("CC={}", cc.display()), format!("CFLAGS=-O2 -I{}/include", libraries.display()), format!("LDFLAGS=-L{}/lib -Wl,--strip-all", libraries.display()), format!("DESTDIR={}", dir.join("out").display())])
            // musl's expressions do not know where a text without a zero ends, so Git takes its own.
            .args(["OBJECT_CREATION_USES_RENAMES", "NO_OPENSSL", "NO_REGEX", "NO_RUST", "NO_PERL", "NO_PYTHON", "NO_TCLTK", "NO_GETTEXT", "NO_EXPAT", "NO_GITWEB", "INSTALL_SYMLINKS", "NO_INSTALL_HARDLINKS", "SKIP_DASHED_BUILT_INS"].map(|o| format!("{o}=1")))
            // A link and a removal for each object take longer in URE than giving it another name.
            .args(["TEST_PROGRAMS=", "UNIT_TESTS_PROG=", "CLAR_TEST_PROG="]);
        quiet(make.arg("install"), &source)?;
        fs::copy(source.join("COPYING"), dir.join("COPYING"))?;
        for n in LICENCES { fs::copy(libraries.join(n), dir.join(n))?; }
        Ok(fs::remove_dir_all(&source)?)
    })
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let out = dir.join("out/usr");
    let mut f = Files::new();
    let core = "/usr/libexec/git-core";
    for (from, to) in [("bin", "/usr/bin"), ("libexec/git-core", core)] {
        for e in fs::read_dir(out.join(from))? {
            let e = e?; let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() || WITHOUT.contains(&&*name) { continue; }
            // Many names for one program, which goes by the name that it is called by.
            let twin = match (from, &*name) {
                ("libexec/git-core", "git" | "scalar" | "git-shell") => Some(format!("/usr/bin/{name}")),
                (_, "git-remote-https" | "git-remote-ftp" | "git-remote-ftps") => Some(format!("{core}/git-remote-http")),
                _ if fs::symlink_metadata(e.path())?.is_symlink() => Some("/usr/bin/git".into()),
                _ => None,
            };
            f.push((format!("{to}/{name}"), match twin { Some(t) => applet(&t), None => fs::read(e.path())? }));
        }
    }
    add(&mut f, &out.join("libexec/git-core/mergetools"), &format!("{core}/mergetools"), &|_| true)?;
    add(&mut f, &out.join("share"), "/usr/share", &|_| true)?;
    f.push(("/usr/src/git/source.tar.xz".into(), fs::read(dir.join("source.tar.xz"))?));
    f.push(("/usr/share/licenses/git/COPYING".into(), fs::read(dir.join("COPYING"))?));
    for n in LICENCES { f.push((format!("/usr/share/licenses/git/{n}"), fs::read(dir.join(n))?)); }
    f.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((Manifest {
        name: "git".into(), version: "2.56.1".into(), title: "Git".into(),
        description: "Keeps the history of files, and gets projects from servers: git clone https://… In the folder, repositories that URE makes are called .gi\u{f074}, because browsers keep pages from making a .git: the Git of the computer does not see them. Without SSH and what needs Perl. Includes its source code in /usr/src/git.".into(),
        license: "GPL-2.0-only".into(), homepage: "https://git-scm.com".into(), ..Manifest::default()
    }, f))
}
