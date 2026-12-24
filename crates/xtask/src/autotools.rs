//! What makes `configure` scripts, in URE: GNU m4, Autoconf, Automake and Libtool, and pkgconf. PHP's `phpize` needs the first two.
use crate::{Res, packages::{Files, Source, add}, python::quiet, root, unix::{kept, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command, thread::available_parallelism};

const M4: Source = Source { url: "https://ftp.gnu.org/gnu/m4/m4-1.4.21.tar.xz", sha256: "f25c6ab51548a73a75558742fb031e0625d6485fe5f9155949d6486a2408ab66" };
const AUTOCONF: Source = Source { url: "https://ftp.gnu.org/gnu/autoconf/autoconf-2.73.tar.xz", sha256: "9fd672b1c8425fac2fa67fa0477b990987268b90ff36d5f016dae57be0d6b52e" };
const AUTOMAKE: Source = Source { url: "https://ftp.gnu.org/gnu/automake/automake-1.20.tar.xz", sha256: "f6f34dad4cbe395715762b0710f7c511e39bd5cf777e6b95818ccbecf7714248" };
const LIBTOOL: Source = Source { url: "https://ftp.gnu.org/gnu/libtool/libtool-2.6.2.tar.xz", sha256: "2ef1067c16c97db930fd740cc9bc3d3ba9a583804ae5ac42cc3e8719e49e191e" };
const PKGCONF: Source = Source { url: "https://distfiles.ariadne.space/pkgconf/pkgconf-3.0.11.tar.xz", sha256: "d0cd841bc8e55b9da888106c00dc256d05b7d1d8e5a46f4be4eb4c5125bd2dc4" };
const LINUX: [&str; 3] = ["--host=wasm32-unknown-linux-musl", "--build=x86_64-pc-linux-gnu", "--prefix=/usr"];
/// `config.guess` as projects get it from these tools.
fn guess(text: &str) -> Option<String> {
    let before = "    x86_64:Linux:*:*)\n";
    (text.matches(before).count() == 1).then(|| text.replace(before, &format!("    wasm32:Linux:*:*)\n\tGUESS=$UNAME_MACHINE-unknown-linux-$LIBC\n\t;;\n{before}")))
}
fn teach(dir: &Path) -> Res {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_symlink() { continue; }
        if p.is_dir() { teach(&p)?; } else if p.file_name().is_some_and(|n| n == "config.guess") { let new = guess(&fs::read_to_string(&p)?).ok_or("config.guess is another than expected")?; fs::write(p, new)?; }
    }
    Ok(())
}
fn files() -> Res<PathBuf> {
    let cc = crate::musl::compiler()?;
    kept("autotools", &[&fs::read(&cc)?, include_bytes!("autotools.rs")], |dir| {
        let at = |name: &str| dir.join(name);
        for s in [&M4, &AUTOCONF, &AUTOMAKE, &LIBTOOL, &PKGCONF] { unpack(s, dir)?; }
        let jobs = format!("-j{}", available_parallelism()?);
        let make = |d: &Path| -> Res { quiet(Command::new("make").arg(&jobs), d)?; quiet(Command::new("make").arg(format!("DESTDIR={}", dir.display())).arg("install"), d) };
        let configure = || { let mut c = Command::new("./configure"); c.env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("ac_cv_c_stack_direction", "-1"), ("sv_cv_stack_direction", "-1"), ("sv_cv_stack_direction_msg", "grows down")]).args(LINUX); c };
        quiet(configure().arg("--disable-nls"), &at("m4-1.4.21"))?;
        quiet(configure().args(["--disable-shared", "--with-pkg-config-dir=/usr/local/lib/pkgconfig:/usr/local/share/pkgconfig:/usr/lib/pkgconfig:/usr/share/pkgconfig", "--with-system-libdir=/usr/lib", "--with-system-includedir=/usr/include"]), &at("pkgconf-3.0.11"))?;
        quiet(configure().args(["--disable-shared", "--disable-ltdl-install"]), &at("libtool-2.6.2"))?;
        // These are scripts.
        for d in ["autoconf-2.73", "automake-1.20"] { quiet(Command::new("./configure").env("M4", "/usr/bin/m4").env("PERL", "/usr/bin/perl").env("EMACS", "no").arg("--prefix=/usr"), &at(d))?; }
        for d in ["m4-1.4.21", "pkgconf-3.0.11", "libtool-2.6.2", "autoconf-2.73", "automake-1.20"] {
            make(&at(d))?;
            let to = at("usr/share/licenses/autotools"); fs::create_dir_all(&to)?;
            for l in ["COPYING", "COPYING.EXCEPTION", "COPYINGv3"] { if at(d).join(l).exists() { fs::copy(at(d).join(l), to.join(format!("{d}-{l}")))?; } }
            fs::remove_dir_all(at(d))?;
        }
        teach(&at("usr/share"))?;
        let libtool = at("usr/bin/libtool");
        let text = fs::read_to_string(&libtool)?.replace(&cc.display().to_string(), "cc --target=wasm32-linux-musl").replace("llvm-", "");
        if text.contains(&root().display().to_string()) { return Err("libtool names a folder of this computer".into()); }
        fs::write(libtool, text)?;
        for d in ["info", "doc"] { fs::remove_dir_all(at("usr/share").join(d)).ok(); }
        Ok(())
    })
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    // The rest of pkgconf's programs are about lists of licences.
    add(&mut f, &dir.join("usr"), "/usr", &|p| !["/bomtool", "/spdxtool", "/pccritic", "/libtool-next-version", "/include/", ".la"].iter().any(|n| p.contains(n)))?;
    f.push(("/usr/bin/pkg-config".into(), b"#!/bin/sh\nexec pkgconf \"$@\"\n".to_vec()));
    Ok((Manifest {
        name: "autotools".into(), version: "2.73".into(), title: "Autotools".into(),
        description: "GNU Autoconf 2.73, Automake 1.20, Libtool 2.6.2 and m4 1.4.21, and pkgconf 3.0.11: they make and run the configure scripts of programs in C and C++. Autoconf and Automake need the package Perl.".into(),
        license: "GPL-3.0-or-later AND GPL-2.0-or-later AND LGPL-2.1-or-later AND ISC".into(), homepage: "https://www.gnu.org/software/autoconf/".into(), ..Manifest::default()
    }, f))
}

#[cfg(test)]
mod tests {
    #[test]
    fn config_guess_learns_of_webassembly() {
        let new = super::guess("    vax:Linux:*:*)\n\t;;\n    x86_64:Linux:*:*)\n\t;;\n").unwrap();
        assert!(new.contains("    wasm32:Linux:*:*)\n\tGUESS=$UNAME_MACHINE-unknown-linux-$LIBC\n\t;;\n    x86_64"));
        assert_eq!(super::guess("nothing"), None);
    }
}
