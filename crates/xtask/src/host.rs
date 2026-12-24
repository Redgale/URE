//! Programs that builds run on this computer and that it may not have: WebKit's build needs Ruby (its interpreter's assembly, offlineasm)
//! and gperf (WebCore's tables of names).
use crate::{Res, packages::{Source, only_entry}, python::quiet, unix::{kept, unpack}};
use std::{path::PathBuf, process::Command};

/// From ruby-lang.org, whose downloads page gives this SHA-256.
const RUBY: Source = Source { url: "https://cache.ruby-lang.org/pub/ruby/3.4/ruby-3.4.10.tar.gz", sha256: "ecee2d072a14f2d14347dd56dfd8fe5c3130abf5117bfaacbda0f4ef9cc429ec" };
/// For Ruby's YAML (psych), which WebCore's generators read; the SHA-256 that distributions check.
pub const LIBYAML: Source = Source { url: "https://github.com/yaml/libyaml/releases/download/0.2.5/yaml-0.2.5.tar.gz", sha256: "c642ae9b75fee120b2d96c712538bd2cf283228d2337df2cf2988e3c02678ef4" };
/// Signed by its maintainer, Bruno Haible (E0FF BD97 5397 F77A 32AB 76EC B630 1D9E 1BBE AC08), whose key is in GNU's keyring.
const GPERF: Source = Source { url: "https://ftp.gnu.org/gnu/gperf/gperf-3.3.tar.gz", sha256: "fd87e0aba7e43ae054837afd6cd4db03a3f2693deb3619085e6ed9d8d9604ad8" };

/// Configures, builds and installs a program's source into its own directory, and gives that directory's bin/. `with` is unpacked
/// in its own directory beside it, whose path the options name as {with}.
fn build(name: &str, s: &Source, with: Option<&Source>, options: &[&str]) -> Res<PathBuf> {
    Ok(kept(name, &[s.sha256.as_bytes(), with.map_or(&b""[..], |w| w.sha256.as_bytes()), options.join(" ").as_bytes()], |dir| {
        let other = match with { Some(w) => { let d = dir.join("with"); std::fs::create_dir(&d)?; unpack(w, &d)?; only_entry(&d)?.display().to_string() } None => String::new() };
        let source = dir.join("source");
        std::fs::create_dir(&source)?;
        unpack(s, &source)?;
        let source = only_entry(&source)?;
        quiet(Command::new("./configure").arg(format!("--prefix={}", dir.join("usr").display())).args(options.iter().map(|o| o.replace("{with}", &other))), &source)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)), &source)?;
        quiet(Command::new("make").arg("install"), &source)?;
        for d in ["source", "with"] { std::fs::remove_dir_all(dir.join(d)).ok(); }
        Ok(())
    })?.join("usr/bin"))
}

/// Only the interpreter and its standard library: no documentation, and none of the gems that bring their own C extensions. It finds its
/// library from where it is, as the directory it is built in is renamed (kept).
pub fn ruby() -> Res<PathBuf> {
    build("ruby-host", &RUBY, Some(&LIBYAML), &["--enable-load-relative", "--disable-install-doc", "--disable-install-rdoc", "--without-gmp", "--with-out-ext=openssl,fiddle,readline", "--with-libyaml-source-dir={with}"])
}
/// The Ruby that the package `ruby` has: it makes and installs the package's files, and must know what they need.
pub fn same_ruby(s: &Source) -> Res<PathBuf> {
    build("ruby-native", s, Some(&LIBYAML), &["--enable-load-relative", "--disable-install-doc", "--disable-install-rdoc", "--disable-yjit", "--disable-zjit", "--without-gmp", "--with-out-ext=openssl,fiddle,readline", "--with-libyaml-source-dir={with}"])
}
pub fn gperf() -> Res<PathBuf> { build("gperf-host", &GPERF, None, &[]) }
