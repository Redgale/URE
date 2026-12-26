//! R for Linux on WebAssembly (ADR 0054), with the packages that belong to it.
use crate::{Res, packages::{Files, Source, add, applet, download, only_entry}, python::{BZIP2, XZ, quiet}, root, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// From CRAN, which gives no SHA-256 beside it.
pub const R: Source = Source { url: "https://cran.r-project.org/src/base/R-4/R-4.6.2.tar.gz", sha256: "c297040f6392b1dac6e5c0eb398422cfdaedf540ae2205edb9ad0d10cb10ee00" };
/// From GitHub, as the next: the SHA-256 that it gives. Only for its Fortran compiler.
const LLVM: Source = Source { url: "https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.5/LLVM-23.1.5-Linux-X64.tar.zst", sha256: "c3107384835f788768f614db610e87fba7077f125ca950eb02a78bab0a308065" };
pub const PCRE: Source = Source { url: "https://github.com/PCRE2Project/pcre2/releases/download/pcre2-10.50/pcre2-10.50.tar.bz2", sha256: "7fab184d17d8f24f52deb4eb3782af7484541913cbc75295c5d292b1cf9e1a1d" };
const HOME: &str = "/usr/lib/R";
const HOST: &str = "--host=wasm32-unknown-linux-musl";

/// PHP's libraries, among them curl, with PCRE2, xz and bzip2.
fn libraries(cc: &Path) -> Res<PathBuf> {
    let (of, base) = (fs::read(cc)?, crate::php::libraries(cc)?);
    kept("r-libraries", &[PCRE.sha256.as_bytes(), XZ.sha256.as_bytes(), BZIP2.sha256.as_bytes(), base.as_os_str().as_encoded_bytes(), &of, include_bytes!("r.rs")], |dir| {
        for d in ["include", "lib", "licenses", "bin"] { quiet(Command::new("cp").arg("-r").arg(base.join(d)).arg(dir), dir)?; }
        let config = dir.join("bin/curl-config");
        fs::write(&config, fs::read_to_string(&config)?.replace(&base.display().to_string(), &dir.display().to_string()))?;
        let run = |c: &mut Command, at: &Path| quiet(c.env("CC", cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("CFLAGS", "-O2"), ("STRICT_CALLS", "1"), ("PROBES_ONLY_LINK", "1")]), at);
        for (name, from, licence, options, targets) in [
            ("pcre2", &PCRE, "LICENCE.md", &["--disable-jit"][..], &["install-libLTLIBRARIES", "install-nodist_includeHEADERS", "install-includeHEADERS", "install-binSCRIPTS", "install-pkgconfigDATA"][..]),
            ("xz", &XZ, "COPYING.0BSD", &["--disable-xz", "--disable-xzdec", "--disable-lzmadec", "--disable-lzmainfo", "--disable-scripts", "--disable-doc", "--disable-nls", "--enable-threads=no"], &["install"]),
        ] {
            let d = dir.join(name); fs::create_dir(&d)?; unpack(from, &d)?;
            let d = only_entry(&d)?;
            run(Command::new("./configure").args([HOST, "--disable-shared", &format!("--prefix={}", dir.display())]).args(options), &d)?;
            run(Command::new("make").arg("-j8").args(targets), &d)?;
            fs::copy(d.join(licence), dir.join(format!("licenses/{name}.txt")))?;
        }
        let d = dir.join("bzip2"); fs::create_dir(&d)?; unpack(&BZIP2, &d)?;
        let d = only_entry(&d)?;
        let parts = ["blocksort", "huffman", "crctable", "randtable", "compress", "decompress", "bzlib"];
        run(Command::new(cc).args(["-O2", "-D_FILE_OFFSET_BITS=64", "-c"]).args(parts.map(|p| format!("{p}.c"))), &d)?;
        quiet(Command::new("llvm-ar").arg("rcs").arg(dir.join("lib/libbz2.a")).args(parts.map(|p| format!("{p}.o"))), &d)?;
        for (a, b) in [("bzlib.h", "include/bzlib.h"), ("LICENSE", "licenses/bzip2.txt")] { fs::copy(d.join(a), dir.join(b))?; }
        for n in ["pcre2", "xz", "bzip2"] { fs::remove_dir_all(dir.join(n))?; }
        Ok(())
    })
}
/// For `cargo xtask fixture r`, too.
fn native(llvm: &Path) -> Res<PathBuf> {
    kept("r-native", &[R.sha256.as_bytes(), llvm.as_os_str().as_encoded_bytes(), include_bytes!("../../../sdk/r/native.sh")], |dir| {
        fs::create_dir(dir.join("source"))?; unpack(&R, &dir.join("source"))?;
        quiet(Command::new("bash").arg(root().join("sdk/r/native.sh")).args([&only_entry(&dir.join("source"))?, llvm]), dir)
    })
}
/// Flang with its modules and its library for this computer, out of 1.1 GB.
fn flang() -> Res<PathBuf> {
    let dir = kept("flang", &[LLVM.sha256.as_bytes()], |dir| quiet(Command::new("tar").args(["-I", "zstd -d --long=30", "-xf"]).arg(download(LLVM.url, LLVM.sha256)?).args(["--wildcards", "*/bin/flang*", "*/include/flang/*", "*/lib/clang/*/finclude/*", "*libflang_rt*"]), dir))?;
    only_entry(&dir)
}
pub fn package() -> Res<(Manifest, Files)> {
    let (cc, cxx, ours) = (crate::musl::compiler()?, crate::musl::compiler_cxx()?, root().join("sdk/r"));
    let (libs, llvm) = (libraries(&cc)?, flang()?);
    let native = native(&llvm)?;
    let made = kept("r", &[R.sha256.as_bytes(), libs.as_os_str().as_encoded_bytes(), native.as_os_str().as_encoded_bytes(), &contents(&ours)?, &fs::read(&cxx)?], |dir| {
        let [source, work] = ["source", "work"].map(|d| dir.join(d));
        fs::create_dir(&source)?; unpack(&R, &source)?;
        quiet(Command::new("bash").arg(ours.join("build.sh")).args([&only_entry(&source)?, &llvm, &libs, &native, &cc, &cxx, &work, &dir.join("out")]), dir)?;
        for d in [source, work] { fs::remove_dir_all(d)?; }
        Ok(())
    })?;
    let mut f = Files::new();
    add(&mut f, &made.join("out/R"), HOME, &|_| true)?;
    for n in ["pcre2", "xz", "bzip2", "curl", "openssl", "zlib"] { if let Ok(t) = fs::read(libs.join(format!("licenses/{n}.txt"))) { f.push((format!("/usr/share/licenses/r/{n}.txt"), t)); } }
    for n in ["COPYING", "COPYRIGHTS"] { f.push((format!("/usr/share/licenses/r/{n}"), fs::read(made.join("out/R/doc").join(n))?)); }
    f.push(("/usr/bin/R".into(), fs::read(made.join("out/R/bin/R"))?));
    f.push(("/usr/bin/Rscript".into(), applet(&format!("{HOME}/bin/Rscript"))));
    // With OpenSSL in it, the program can only be passed on under version 3.
    Ok((Manifest {
        name: "r".into(), version: "4.6.2".into(), title: "R".into(),
        description: "R for statistics, with the packages that belong to it. Packages from CRAN can be added if all of their code is in R.".into(),
        license: "GPL-3.0-only".into(), homepage: "https://www.r-project.org".into(), ..Manifest::default()
    }, f))
}
