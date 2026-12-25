//! curl, and the libraries that most programs in C and C++ ask for: zlib, which is built in, and libcurl with OpenSSL in the package `curl`.
use crate::{Res, packages::{Files, add}};
use pkg::Manifest;
use std::fs;

const LIB: &str = "/usr/lib/wasm32-linux-musl";
const INCLUDE: &str = "/usr/include/wasm32-linux-musl";

/// What `pkg-config` says of a library that lies where the compiler looks by itself.
fn told(name: &str, version: &str, about: &str, needs: &str, links: &str) -> (String, Vec<u8>) {
    (format!("{LIB}/pkgconfig/{name}.pc"), format!("libdir={LIB}\nincludedir={INCLUDE}\n\nName: {name}\nDescription: {about}\nVersion: {version}\nRequires: {needs}\nLibs: -L${{libdir}} {links}\nCflags: -I${{includedir}}\n").into_bytes())
}
pub fn zlib() -> Res<(Manifest, Files)> {
    let from = crate::ruby::libraries(&crate::musl::compiler()?)?;
    let mut f = Files::new();
    for (at, to) in [("lib/libz.a", format!("{LIB}/libz.a")), ("include/zlib.h", format!("{INCLUDE}/zlib.h")), ("include/zconf.h", format!("{INCLUDE}/zconf.h")), ("licenses/zlib.txt", "/usr/share/licenses/zlib/LICENSE".into())] { f.push((to, fs::read(from.join(at))?)); }
    f.push(told("zlib", "1.4", "Compression as in gzip, PNG and ZIP", "", "-lz"));
    Ok((Manifest {
        name: "zlib".into(), version: "1.4".into(), title: "zlib".into(),
        description: "Compression as in gzip, PNG and ZIP, for programs in C and C++: cc program.c -lz.".into(),
        license: "Zlib".into(), homepage: "https://zlib.net".into(), ..Manifest::default()
    }, f))
}
pub fn package() -> Res<(Manifest, Files)> {
    let from = crate::php::libraries(&crate::musl::compiler()?)?;
    let mut f = Files::new();
    for n in ["curl", "wcurl"] { f.push((format!("/usr/bin/{n}"), fs::read(from.join("bin").join(n))?)); }
    f.push(("/usr/bin/openssl".into(), fs::read(crate::openssl::command()?)?));
    // What it says of where it lies, where that is in URE.
    let config: String = fs::read_to_string(from.join("bin/curl-config"))?.lines().map(|l| match l.trim_start() {
        t if t.starts_with("prefix=") => "prefix=/usr\n".into(),
        t if t.contains("--host=") => "    echo\n".into(),
        t if t.starts_with("echo ") && t.contains("linux-cc") => "    echo cc\n".into(),
        t if t.contains("/lib/libcurl.a") => format!("      echo \"{LIB}/libcurl.a -lssl -lcrypto -lz\"\n"),
        _ => format!("{l}\n").replace("${exec_prefix}/lib", LIB).replace("${prefix}/include", INCLUDE),
    }).collect();
    if config.contains("/target/") { return Err("curl-config names a folder of this computer".into()); }
    f.push(("/usr/bin/curl-config".into(), config.into_bytes()));
    f.push(("/usr/share/aclocal/libcurl.m4".into(), fs::read(from.join("share/aclocal/libcurl.m4"))?));
    for n in ["libcurl.a", "libssl.a", "libcrypto.a"] { f.push((format!("{LIB}/{n}"), fs::read(from.join("lib").join(n))?)); }
    for d in ["curl", "openssl"] { add(&mut f, &from.join("include").join(d), &format!("{INCLUDE}/{d}"), &|_| true)?; }
    for n in ["curl", "openssl"] { f.push((format!("/usr/share/licenses/curl/{n}.txt"), fs::read(from.join(format!("licenses/{n}.txt")))?)); }
    f.push(told("libcrypto", "3.5.10", "OpenSSL's cryptography", "", "-lcrypto"));
    f.push(told("libssl", "3.5.10", "OpenSSL's TLS", "libcrypto", "-lssl"));
    f.push(told("openssl", "3.5.10", "OpenSSL", "libssl libcrypto", ""));
    f.push(told("libcurl", "8.24.0", "Transfers files with HTTP, FTP and others", "libssl libcrypto zlib", "-lcurl"));
    Ok((Manifest {
        name: "curl".into(), version: "8.24.0".into(), title: "curl".into(),
        description: "Downloads and sends files from the command line: curl https://example.org. With the command openssl, and libcurl and OpenSSL 3.5.10 for programs in C and C++: cc program.c $(pkg-config --cflags --libs libcurl).".into(),
        license: "curl AND Apache-2.0".into(), homepage: "https://curl.se".into(), ..Manifest::default()
    }, f))
}
