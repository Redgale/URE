//! OpenSSL for programs that link it into themselves, and the certificates that all programs trust (ADR 0035).
use crate::{Res, packages::{Source, download, only_entry}, python::quiet, unix::{kept, unpack}};
use std::{fs, path::PathBuf, process::Command};

const OPENSSL: Source = Source { url: "https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz", sha256: "809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03" };
/// Mozilla's list of certificate authorities, as curl's project extracts it.
const AUTHORITIES: Source = Source { url: "https://curl.se/ca/cacert-2026-12-03.pem", sha256: "e356a5219f234da64b8589947e3a6f1ed9fc0906358c8d354d804bf3c0ff2f12" };

/// Where programs look for them, and OpenSSL's settings: /etc/ssl/cert.pem as on Alpine and the BSDs, which is OpenSSL's own default too, and Debian's place.
pub fn authorities() -> Res<Vec<(String, Vec<u8>)>> {
    let pem = fs::read(download(AUTHORITIES.url, AUTHORITIES.sha256)?)?;
    let mut all: Vec<_> = ["/etc/ssl/cert.pem", "/etc/ssl/certs/ca-certificates.crt"].map(|p| (p.to_string(), pem.clone())).into();
    // OpenSSL's own settings, which programs that make keys and certificates read.
    let conf = Command::new("tar").arg("xOf").arg(download(OPENSSL.url, OPENSSL.sha256)?).arg("openssl-3.5.10/apps/openssl.cnf").output()?.stdout;
    if conf.is_empty() { return Err("OpenSSL's archive has no openssl.cnf".into()); }
    all.push(("/etc/ssl/openssl.cnf".into(), conf));
    Ok(all)
}
/// include/, lib/ and LICENSE.txt, made with this compiler. It has no assembly for WebAssembly, and nothing that needs `fork`, engines or modules.
pub fn openssl(cc: &(PathBuf, Vec<u8>)) -> Res<PathBuf> {
    kept("openssl", &[OPENSSL.sha256.as_bytes(), &cc.1, include_bytes!("tls.rs")], |dir| {
        unpack(&OPENSSL, dir)?;
        let source = only_entry(dir)?;
        let without = ["asm", "shared", "dso", "engine", "async", "tests", "apps", "afalgeng", "ktls", "ui-console", "secure-memory", "docs", "module"].map(|n| format!("no-{n}"));
        quiet(Command::new("./Configure").env("CC", &cc.0).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").args(["linux-generic32", "--prefix=/usr", "--openssldir=/etc/ssl", "--libdir=lib"]).args(without)
            // wasi-libc has the strerror_r of POSIX.
            .args(["-O2", "-U_GNU_SOURCE"]), &source)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)).arg("build_libs"), &source)?;
        for d in ["include", "lib"] { fs::create_dir(dir.join(d))?; }
        for l in ["libssl.a", "libcrypto.a"] { fs::copy(source.join(l), dir.join("lib").join(l))?; }
        quiet(Command::new("cp").args(["-r", "include/openssl"]).arg(dir.join("include/openssl")), &source)?;
        fs::copy(source.join("LICENSE.txt"), dir.join("LICENSE.txt"))?;
        Ok(fs::remove_dir_all(&source)?)
    })
}
