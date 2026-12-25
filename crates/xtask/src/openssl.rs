//! The command `openssl`, which people make keys and certificates with. What programs link is made elsewhere (tls.rs), as it leaves out what only this needs.
use crate::{Res, packages::{Source, only_entry}, python::quiet, unix::{contents, kept, unpack}};
use std::{fs, path::PathBuf, process::Command};

/// As in tls.rs, which would make .NET, Node and Python anew if it were changed to share this.
const OPENSSL: Source = Source { url: "https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz", sha256: "809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03" };

pub fn command() -> Res<PathBuf> {
    let (cc, libc) = (crate::musl::compiler()?, crate::musl::musl()?);
    Ok(kept("openssl-command", &[OPENSSL.sha256.as_bytes(), &contents(&libc)?, &fs::read(&cc)?, include_bytes!("openssl.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&OPENSSL, dir)?;
        let source = only_entry(dir)?;
        // There is no assembly for WebAssembly, and no TLS, engine or certificate directory of the system's kernel.
        let without = ["asm", "shared", "dso", "engine", "tests", "afalgeng", "ktls", "docs", "module"].map(|n| format!("no-{n}"));
        quiet(Command::new("./Configure").env("CC", &cc).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").args(["linux-generic32", "--prefix=/usr", "--openssldir=/etc/ssl", "--libdir=lib"]).args(without).args(["-O2", "-Wl,--strip-all"]), &source)?;
        for what in ["build_generated", "apps/openssl"] { quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)).arg(what), &source)?; }
        fs::copy(source.join("apps/openssl"), dir.join("openssl"))?;
        Ok(fs::remove_dir_all(&source)?)
    })?.join("openssl"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_is_the_version_that_programs_link() { let l = |t: &str| t.lines().find(|l| l.starts_with("const OPENSSL")).map(String::from); assert_eq!(l(include_str!("openssl.rs")), l(include_str!("tls.rs"))); }
}
