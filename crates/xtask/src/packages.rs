//! Packages, inside the HTML files and as dist/*.urepkg, made from upstream releases that are pinned by hash.
use base64::prelude::{BASE64_STANDARD, Engine as _};
use crate::{Res, image::guest, root, run};
use pkg::Manifest;
use std::{fs, io::Write, path::{Path, PathBuf}, process::Command};

pub struct Source { pub url: &'static str, pub sha256: &'static str }
/// Clang, LLD and the LLVM tools as one WASI program, with Clang's own headers.
const CLANG: Source = Source { url: "https://registry.npmjs.org/@yowasp/clang/-/clang-22.0.0-git20695-13.tgz", sha256: "1fb5582be2ef27b0d2452ea5972b59bbc64b6cbbf99c33c4ac3510c60f3f56d6" };
/// The C and C++ libraries. Exceptions need the same LLVM release as the compiler: sdk 33 is the one with LLVM 22.
pub const SYSROOT: Source = Source { url: "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-33/wasi-sysroot-33.0%2Bm.tar.gz", sha256: "063bc1b56582b9923e08ac9b89e58789618d851763f01530b3ff20b9e5df0ca3" };
const BUILTINS: Source = Source { url: "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-33/libclang_rt-33.0%2Bm.tar.gz", sha256: "d3302760b78c8c50f2875650833b3584479131eab9ec2e6c72f7dfec26288be3" };

/// What C++ exceptions need from LLVM's unwinder on WebAssembly.
const UNWIND: Source = Source { url: "https://raw.githubusercontent.com/llvm/llvm-project/llvmorg-22.1.0/libunwind/src/Unwind-wasm.c", sha256: "ab81b5759fc30425ec59fa395c90dd04d48eef8b7b1541924d32074d5917130e" };
const MAKE: Source = Source { url: "https://ftp.gnu.org/gnu/make/make-4.4.1.tar.gz", sha256: "dd16fb1d67bfab79a72f5e8390735c49e3e8e70b4945a15ab1f81ddb78658fb3" };

/// rustc 1.83 for WASI with threads, and the standard library for wasm32-wasip1. Built by the project's public workflow
/// from github.com/oligamiq/rust at cf327c2068549194a29160499c2ecafa9061e46e.
const RUSTC: Source = Source { url: "https://github.com/oligamiq/rust_wasm/releases/download/v3.0.0-release/rustc_unwind_opt.wasm.tar.gz", sha256: "874588dc64af5e3d4805603d141d1dd2a7ffc24c9f22726fe731b7cf754e3bfb" };
const RUST_STD: Source = Source { url: "https://github.com/oligamiq/rust_wasm/releases/download/v3.0.0-release/wasm32-wasip1.tar.gz", sha256: "c821557a915c62d523cdf70372ec5fc37b305ed8c12c5bdd0d9ad318598b010d" };

/// Downloads once into target/downloads and checks the hash.
pub fn download(url: &str, sha256: &str) -> Res<PathBuf> {
    let dir = root().join("target/downloads");
    let file = dir.join(sha256);
    fs::create_dir_all(&dir)?;
    if !file.exists() {
        let part = file.with_extension("part");
        let get = |url: &str| { println!("downloading {url}"); run(Command::new("curl").args(["--fail", "--location", "--silent", "--show-error", "--connect-timeout", "20", "--retry", "3", "--output"]).arg(&part).arg(url)) };
        // musl's own server is sometimes away. The hash decides, so it does not matter who sends the file.
        let mirror = url.strip_prefix("https://musl.libc.org/releases/").map(|name| format!("https://sources.buildroot.net/musl/{name}"));
        get(url).or_else(|e| mirror.map_or(Err(e), |m| get(&m)))?;
        fs::rename(part, &file)?;
    }
    if pkg::hash(&fs::read(&file)?) != sha256 { fs::remove_file(&file)?; return Err(format!("{url} does not have the expected hash").into()); }
    Ok(file)
}
/// Downloads an archive and unpacks it next to itself.
pub fn fetch(s: &Source) -> Res<PathBuf> {
    let out = root().join("target/downloads").join(format!("{}.d", s.sha256));
    if out.exists() { return Ok(out); }
    let file = download(s.url, s.sha256)?;
    let part = out.with_extension("unpacking");
    fs::remove_dir_all(&part).ok(); fs::create_dir_all(&part)?;
    run(Command::new("tar").arg("xf").arg(&file).arg("-C").arg(&part))?;
    fs::rename(part, &out)?;
    Ok(out)
}

/// Rust brings the linker for WebAssembly that Clang looks for.
pub fn linker() -> Res<PathBuf> {
    let out = Command::new(std::env::var("RUSTC").unwrap_or("rustc".into())).args(["--print", "sysroot"]).output()?;
    let lib = Path::new(String::from_utf8(out.stdout)?.trim()).join("lib/rustlib");
    for e in fs::read_dir(&lib)? { let p = e?.path().join("bin/gcc-ld"); if p.join("wasm-ld").exists() { return Ok(p); } }
    Err(format!("no wasm-ld in {}", lib.display()).into())
}
/// What building C for URE on this machine takes, in the layout the package gives it as well.
pub struct Sdk { pub headers: [PathBuf; 2], pub libraries: PathBuf, pub builtins: PathBuf, pub ours: PathBuf }
fn sdk() -> Res<Sdk> {
    let (sysroot, builtins) = (only_entry(&fetch(&SYSROOT)?)?, only_entry(&fetch(&BUILTINS)?)?);
    let (headers, dir) = ([root().join("sdk/libc/include"), sysroot.join("include/wasm32-wasip1")], root().join("target/system"));
    let ours = dir.join("libure.a");
    crate::image::start_object()?;
    let sdk = Sdk { headers, libraries: sysroot.join("lib/wasm32-wasip1"), builtins: builtins.join("wasm32-unknown-wasip1/libclang_rt.builtins.a"), ours };
    // Others may be reading what is here, or making it: only when something changed, and one at a time.
    let _alone = crate::unix::alone(&dir.join(".sdk.lock"))?;
    let mut from = [SYSROOT.sha256, BUILTINS.sha256, UNWIND.sha256].concat().into_bytes();
    for d in ["sdk/libc", "sdk/c", "sdk/cxx"] { from.extend(crate::unix::contents(&root().join(d))?); }
    from.extend(Command::new("clang").arg("--version").output()?.stdout); from.extend(include_bytes!("packages.rs"));
    let (stamp, key) = (dir.join("sdk.stamp"), pkg::hash(&from));
    if fs::read_to_string(&stamp).is_ok_and(|s| s == key) { return Ok(sdk); }
    fs::remove_file(&stamp).ok();
    let parts = ["process", "signal", "terminal", "files", "tz", "regcomp", "start", "environment", "dl", "memory", "socket", "poll", "threads", "linux"].map(|n| (root().join(format!("sdk/libc/{n}.c")), dir.join(format!("{n}.o"))));
    for (source, object) in &parts { run(sdk.clang().args(["-Wall", "-Werror", "-D_GNU_SOURCE", "-mllvm", "-wasm-enable-sjlj", "-mexception-handling", "-c"]).args(source.ends_with("threads.c").then_some("-matomics")).arg(source).arg("-o").arg(object))?; }
    fs::remove_file(&sdk.ours).ok();
    run(Command::new("llvm-ar").arg("rcs").arg(&sdk.ours).args(parts.iter().map(|p| &p.1)))?;
    // A program that may load libraries contains all of libure.a, and must not contain a second main.
    let main = |p: &&(PathBuf, PathBuf)| p.1.ends_with("environment.o") || p.1.ends_with("start.o");
    for (name, objects) in [("libure-only.a", parts.iter().filter(|p| !main(p)).collect::<Vec<_>>()), ("liburemain.a", parts.iter().filter(main).collect())] {
        fs::remove_file(dir.join(name)).ok();
        run(Command::new("llvm-ar").arg("rcs").arg(dir.join(name)).args(objects.iter().map(|p| &p.1)))?;
    }
    // libffi stands apart, as programs that link it share their function table.
    let ffi = dir.join("ffi.o");
    run(sdk.clang().args(["-Wall", "-Werror", "-c"]).arg(root().join("sdk/libc/ffi.c")).arg("-o").arg(&ffi))?;
    fs::remove_file(dir.join("libffi.a")).ok();
    run(Command::new("llvm-ar").arg("rcs").arg(dir.join("libffi.a")).arg(&ffi))?;
    // Every thread has its own record of where an exception lands, for which this must be compiled like the programs that throw.
    let (unwind, object) = (dir.join("libunwind.a"), dir.join("Unwind-wasm.o"));
    run(sdk.clang().args(["-w", "-x", "c", "-matomics", "-fwasm-exceptions", "-mllvm", "-wasm-use-legacy-eh=false", "-c", "-I"]).arg(root().join("sdk/cxx")).arg("-isystem").arg(sdk.headers[1].join("eh")).arg(download(UNWIND.url, UNWIND.sha256)?).arg("-o").arg(&object))?;
    fs::copy(sdk.libraries.join("eh/libunwind.a"), &unwind)?;
    run(Command::new("llvm-ar").arg("d").arg(&unwind).arg("Unwind-wasm.c.o"))?;
    run(Command::new("llvm-ar").arg("rs").arg(&unwind).arg(&object))?;
    // Nor a second choice of how main is called.
    fs::copy(sdk.libraries.join("libc.a"), dir.join("libc-all.a"))?;
    run(Command::new("llvm-ar").arg("d").arg(dir.join("libc-all.a")).arg("__main_void.c.obj"))?;
    fs::write(&stamp, key)?;
    Ok(sdk)
}

impl Sdk {
    pub fn get() -> Res<Sdk> { sdk() }
    fn clang(&self) -> Command {
        let mut c = Command::new("clang");
        c.args(["--target=wasm32-wasip1", "-O2", "-D_WASI_EMULATED_SIGNAL", "-D_WASI_EMULATED_PROCESS_CLOCKS", "-nostdlibinc"]);
        for h in &self.headers { c.arg("-isystem").arg(h); }
        c
    }
    /// Links objects into a program, as `cc` does in URE.
    fn link(&self, objects: &[PathBuf], out: &Path) -> Res {
        run(Command::new(linker()?.join("wasm-ld")).args(["-m", "wasm32", "--strip-all", "-z", "stack-size=8388608", "--stack-first"]).arg(self.libraries.join("crt1-command.o")).arg(crate::image::start_object()?).args(objects).arg("-L").arg(&self.libraries).arg(&self.ours).args(["-lwasi-emulated-signal", "-lwasi-emulated-process-clocks", "-lc"]).arg(&self.builtins).arg("-o").arg(out))
    }
}

pub type Files = Vec<(String, Vec<u8>)>;
/// Adds a directory's files under `to`, as far as `want` accepts their relative paths.
pub fn add(files: &mut Files, from: &Path, to: &str, want: &dyn Fn(&str) -> bool) -> Res {
    let mut todo = vec![String::new()];
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(from.join(&dir))? {
            let e = e?;
            let path = format!("{dir}{}", e.file_name().to_string_lossy());
            if e.file_type()?.is_dir() { todo.push(format!("{path}/")); } else if want(&path) { files.push((format!("{to}/{path}"), fs::read(e.path())?)); }
        }
    }
    Ok(())
}
pub fn only_entry(dir: &Path) -> Res<PathBuf> { Ok(fs::read_dir(dir)?.next().ok_or("empty archive")??.path()) }
pub fn applet(target: &str) -> Vec<u8> { format!("#!ure-applet {target}\n").into_bytes() }

/// What is needed first in a new folder, where a browser writes about 500 files in a second: programs, then what compiles C for Linux, then
/// C++, and last what few ask for: Linux's own headers and WASI's.
fn first(path: &str) -> u8 {
    let within = |dirs: &[&str]| dirs.iter().any(|d| path.starts_with(d));
    if within(&["/usr/bin/", "/usr/lib/llvm/"]) { return 0; }
    if within(&["/usr/include/wasm32-linux-musl/"]) { return if within(&["linux", "drm", "rdma", "sound", "misc", "mtd", "xen", "video", "scsi"].map(|d| format!("/usr/include/wasm32-linux-musl/{d}/")).each_ref().map(String::as_str)) { 3 } else { 1 }; }
    // The libraries of both compress much better beside each other.
    if within(&["/usr/lib/wasm32-linux-musl/", "/usr/lib/wasm32-wasip1/", "/usr/lib/clang/"]) { return 1; }
    if within(&["/usr/include/wasm32-wasip1/"]) { return 3; }
    2
}

/// The contents of the built-in programs are unpacked in pieces of this size, several at the same time.
const PIECE: usize = 32 << 20;
/// The programs that every HTML file contains: their id, and a line in base64 that says what there is, before one for each piece.
pub fn builtin() -> Res<(String, String)> {
    let sdk = sdk()?;
    let mut all = vec![crate::browser::browser()?, crate::unix::bash()?, crate::unix::toybox()?, crate::gnu::package()?, crate::nano::package()?, zones()?, crate::terminfo::terminfo()?, make(&sdk)?, js(&sdk)?, clang(&sdk)?, crate::python::python()?, crate::lua::lua()?, crate::pkgconf::pkgconf()?, crate::curl::zlib()?, crate::unzip::unzip()?];
    let home = std::env::var("HOME").unwrap_or_default();
    for (_, files) in &mut all { nameless(files, &home)?; }
    let (index, contents) = kernel::builtin::pack(all, &first)?;
    // Compressing takes a while, so the result is kept.
    let dir = root().join("target/builtin");
    let at = dir.join(format!("{}.txt", index.id));
    if let Ok(b) = fs::read_to_string(&at) { return Ok((index.id, b)); }
    println!("compressing the built-in programs ({:.0} MB)", contents.len() as f64 / 1e6);
    let xz = |b: &[u8]| -> std::io::Result<Vec<u8>> {
        let mut o = lzma_rust2::XzOptions::with_preset(9);
        // Unpacking takes this much memory for each piece.
        o.lzma_options.dict_size = PIECE as u32;
        let mut z = lzma_rust2::XzWriter::new(vec![], o)?;
        z.write_all(b)?;
        z.finish()
    };
    let pieces = std::thread::scope(|s| contents.chunks(PIECE).map(|c| s.spawn(move || xz(c))).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("no panic")).collect::<Result<Vec<_>, _>>())?;
    let head = kernel::builtin::Head { pieces: contents.chunks(PIECE).map(|c| c.len() as u64).collect(), index: xz(&usi::encode(&index))? };
    let text = std::iter::once(usi::encode(&head)).chain(pieces).map(|b| BASE64_STANDARD.encode(b)).collect::<Vec<_>>().join("\n");
    fs::remove_dir_all(&dir).ok(); fs::create_dir_all(&dir)?;
    fs::write(&at, &text)?;
    Ok((index.id, text))
}

/// Rust is only made on request: nobody here has rebuilt its compiler from source (ADR 0012).
pub fn build(name: Option<&str>) -> Res { match name { Some("rust") => save(rust()?), Some("kotlin") => save(crate::kotlin::kotlin()?), Some("r") => save(crate::r::package()?), Some("go") => save(crate::go::package()?), Some("dotnet") => save(crate::dotnet::package()?), Some("python") => save(crate::python::python()?), Some("java") => save(crate::java::java()?), Some("javafx") => save(crate::javafx::javafx()?), Some("maven") => save(crate::maven::maven()?), Some("jedit") => save(crate::jedit::jedit()?), Some("bluej") => save(crate::bluej::bluej()?), Some("node") => save(crate::node::node()?), Some("x11") => save(crate::x11::x11()?), Some("sdl") => save(crate::x11::sdl()?), Some("fltk") => save(crate::x11::fltk()?), Some("perl") => save(crate::perl::perl()?), Some("ruby") => save(crate::ruby::ruby()?), Some("php") => save(crate::php::php()?), Some("autotools") => save(crate::autotools::package()?), Some("cmake") => save(crate::cmake::package()?), Some("luarocks") => save(crate::lua::luarocks()?), Some("curl") => save(crate::curl::package()?), Some("gettext") => save(crate::gettext::package()?), Some("gtk") => save(crate::gtk::package()?), Some("git") => save(crate::git::package()?), Some("browser") => save(crate::browser::browser()?), _ => Err("which package: gtk, gettext, rust, python, java, javafx, maven, jedit, bluej, node, x11, sdl, fltk, perl, ruby, php, go, dotnet, r, kotlin, curl, luarocks, cmake, git or autotools?".into()) } }
/// Compilers write into programs where their sources lay, and so the name of who builds URE. That becomes a folder of the same length, as lengths are written there too.
fn nameless(files: &mut Files, home: &str) -> Res {
    if home.len() < 2 { return Ok(()); }
    let home = home.as_bytes();
    let other: Vec<u8> = b"/usr/src/ure".iter().copied().chain(std::iter::repeat(b'_')).take(home.len()).collect();
    let find = memchr::memmem::Finder::new(home);
    for (name, b) in files {
        if name.ends_with(".rdb") { databases(b, &find, &other).map_err(|e| format!("{name}: {e}"))?; }
        if let Some(new) = renamed(b, &find, &other) { *b = new; }
    }
    Ok(())
}
/// These bytes with the other folder, if they contain the one to find, also in what is compressed in them. Archives that cannot be read are data that only begins like one.
fn renamed(b: &[u8], find: &memchr::memmem::Finder, other: &[u8]) -> Option<Vec<u8>> {
    use std::io::{Cursor, Read};
    if b.starts_with(&[0x1f, 0x8b]) {
        let mut plain = vec![]; flate2::read::MultiGzDecoder::new(b).read_to_end(&mut plain).ok()?;
        let new = renamed(&plain, find, other)?;
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::best()); z.write_all(&new).ok()?;
        return z.finish().ok();
    }
    if b.starts_with(b"PK\x03\x04") {
        let mut from = zip::ZipArchive::new(Cursor::new(b)).ok()?;
        let (mut to, mut changed) = (zip::ZipWriter::new(Cursor::new(vec![])), false);
        for i in 0..from.len() {
            let mut e = from.by_index(i).ok()?; let mut plain = vec![]; e.read_to_end(&mut plain).ok()?;
            let Some(new) = renamed(&plain, find, other) else { drop(e); to.raw_copy_file(from.by_index_raw(i).ok()?).ok()?; continue };
            let mut how = zip::write::SimpleFileOptions::default().compression_method(e.compression());
            if let Some(t) = e.last_modified() { how = how.last_modified_time(t); }
            if let Some(m) = e.unix_mode() { how = how.unix_permissions(m); }
            to.start_file(e.name().ok()?, how).ok()?; to.write_all(&new).ok()?; changed = true;
        }
        return if changed { Some(to.finish().ok()?.into_inner()) } else { None };
    }
    let at: Vec<usize> = find.find_iter(b).collect();
    if at.is_empty() { return None; }
    let mut b = b.to_vec();
    for i in at { b[i..i + other.len()].copy_from_slice(other); }
    Some(b)
}
/// R's databases of functions and help: blocks of a length and what zlib made of so many bytes. Another file knows where each begins, so none may become longer; what follows a shorter one's end is not read.
fn databases(b: &mut [u8], find: &memchr::memmem::Finder, other: &[u8]) -> Res {
    use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
    let mut at = 0;
    while at + 6 < b.len() {
        let size = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
        if b[at + 4] != 0x78 || size > 1 << 28 { at += 1; continue; }
        let (mut z, mut plain) = (Decompress::new(true), Vec::with_capacity(size + 1));
        if !matches!(z.decompress_vec(&b[at + 4..], &mut plain, FlushDecompress::Finish), Ok(Status::StreamEnd)) || plain.len() != size { at += 1; continue; }
        let long = z.total_in() as usize;
        // Where the new name takes more room than there is, slashes do: they are the shortest that can be, and lead nowhere either.
        let slashes = vec![b'/'; other.len()];
        let fits = |name: &[u8], level| {
            let new = renamed(&plain, find, name)?;
            let (mut z, mut packed) = (Compress::new(Compression::new(level), true), Vec::with_capacity(long + 1));
            (matches!(z.compress_vec(&new, &mut packed, FlushCompress::Finish), Ok(Status::StreamEnd)) && packed.len() <= long).then_some(packed)
        };
        if find.find(&plain).is_some() {
            let packed = [other, &slashes].into_iter().find_map(|name| [9, 8, 7, 6].into_iter().find_map(|level| fits(name, level))).ok_or_else(|| format!("the block at {at} becomes longer"))?;
            b[at + 4..at + 4 + packed.len()].copy_from_slice(&packed); b[at + 4 + packed.len()..at + 4 + long].fill(0);
        }
        at += 4 + long;
    }
    Ok(())
}
fn save((m, mut files): (Manifest, Files)) -> Res {
    nameless(&mut files, &std::env::var("HOME").unwrap_or_default())?;
    let out = root().join("dist").join(format!("{}.urepkg", m.name));
    let b = pkg::pack(m, files)?;
    fs::create_dir_all(root().join("dist"))?;
    fs::write(&out, &b)?;
    println!("{} ({:.1} MB)", out.display(), b.len() as f64 / 1e6);
    Ok(())
}

/// JavaScript and TypeScript (crates/js).
fn js(sdk: &Sdk) -> Res<(Manifest, Files)> {
    let flags = format!("--target=wasm32-wasip1 -nostdlibinc -isystem {} -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS", sdk.headers[1].display());
    let f = vec![
        ("/usr/bin/js".into(), crate::image::guest_with_c("js", &flags)?),
        ("/usr/share/licenses/js/THIRD_PARTY.txt".into(), format!("{}\n{}\n{}", crate::image::licences_of("js")?, "=".repeat(78), fs::read_to_string(root().join("crates/xtask/licenses/node-inspect.txt"))?).into_bytes()),
    ];
    Ok((Manifest {
        name: "js".into(), version: env!("CARGO_PKG_VERSION").into(), title: "JavaScript and TypeScript".into(),
        description: "Runs JavaScript and TypeScript programs with QuickJS and a part of Node's API: files, paths, processes, events, timers, modules and packages. No network functions and no native addons yet. TypeScript types are removed, not checked.".into(),
        license: "(MIT OR Apache-2.0) AND MIT".into(), homepage: "https://github.com/quickjs-ng/quickjs".into(), ..Manifest::default()
    }, f))
}
/// The IANA time zone database, for whatever asks about places: both C libraries, Python, Java. The desktop links /etc/localtime to one.
fn zones() -> Res<(Manifest, Files)> {
    let version = jiff_tzdb::VERSION.ok_or("the time zone database has no version")?;
    let mut f: Files = jiff_tzdb::available().filter_map(jiff_tzdb::get).map(|(name, data)| (format!("/usr/share/zoneinfo/{name}"), data.to_vec())).collect();
    if f.len() < 500 { return Err(format!("only {} time zones", f.len()).into()); }
    f.push(("/usr/share/licenses/tzdata/LICENSE.txt".into(), b"The time zone database (https://www.iana.org/time-zones) is in the public domain. It was compiled by the jiff-tzdb project\n(https://github.com/BurntSushi/jiff), under the MIT licence or the Unlicense.\n".to_vec()));
    Ok((Manifest {
        name: "tzdata".into(), version: version.into(), title: "Time zones".into(),
        description: "The IANA time zone database: the offsets and clock changes of all places.".into(),
        license: "LicenseRef-Public-Domain".into(), homepage: "https://www.iana.org/time-zones".into(), ..Manifest::default()
    }, f))
}
/// GNU make. Its licence asks for the source next to the program, so the package contains all that is needed to build it.
fn make(sdk: &Sdk) -> Res<(Manifest, Files)> {
    let (ours, dir) = (root().join("sdk/make"), root().join("target/make"));
    let source = dir.join("make-4.4.1");
    let archive = root().join("target/downloads").join(MAKE.sha256);
    fetch(&MAKE)?;
    fs::remove_dir_all(&dir).ok(); fs::create_dir_all(&dir)?;
    run(Command::new("tar").arg("xzf").arg(&archive).arg("-C").arg(&dir))?;
    run(Command::new("patch").args(["--quiet", "-p1", "-d"]).arg(&source).arg("-i").arg(ours.join("ure.patch")))?;
    fs::copy(ours.join("config.h"), source.join("src/config.h"))?;
    for h in ["fnmatch", "glob"] { fs::copy(source.join(format!("lib/{h}.in.h")), source.join(format!("lib/{h}.h")))?; }
    let mut objects = vec![];
    for (d, files) in [("src", "ar arscan commands default dir expand file function getopt getopt1 guile hash implicit job load loadapi main misc output posixos read remake remote-stub rule shuffle signame strcache variable version vpath"), ("lib", "concat-filename findprog-in fnmatch getloadavg glob")] {
        for f in files.split(' ') {
            let o = dir.join(format!("{f}.o"));
            run(sdk.clang().args(["-w", "-DHAVE_CONFIG_H", "-DLIBDIR=\"/usr/lib\"", "-DINCLUDEDIR=\"/usr/include\"", "-DLOCALEDIR=\"/usr/share/locale\"", "-I"]).arg(source.join("src")).arg("-I").arg(source.join("lib")).arg("-c").arg(source.join(d).join(format!("{f}.c"))).arg("-o").arg(&o))?;
            objects.push(o);
        }
    }
    let out = dir.join("make.wasm");
    sdk.link(&objects, &out)?;
    let f = vec![
        ("/usr/bin/make".into(), fs::read(&out)?),
        ("/usr/share/licenses/make/COPYING".into(), fs::read(source.join("COPYING"))?),
        ("/usr/share/licenses/make/wasi-libc.txt".into(), fs::read(root().join("crates/xtask/licenses/wasi-libc.txt"))?),
        ("/usr/src/make/make-4.4.1.tar.gz".into(), fs::read(&archive)?),
        ("/usr/src/make/ure.patch".into(), fs::read(ours.join("ure.patch"))?),
        ("/usr/src/make/config.h".into(), fs::read(ours.join("config.h"))?),
        ("/usr/src/make/build.sh".into(), fs::read(ours.join("build.sh"))?),
    ];
    Ok((Manifest {
        name: "make".into(), version: "4.4.1".into(), title: "GNU make".into(),
        description: "Builds projects from Makefiles. Includes its source code in /usr/src/make, as its licence asks.".into(),
        license: "GPL-3.0-or-later".into(), homepage: "https://www.gnu.org/software/make/".into(), ..Manifest::default()
    }, f))
}
fn rust() -> Res<(Manifest, Files)> {
    let std = "/usr/lib/rust/lib/rustlib/wasm32-wasip1/lib";
    let mut f: Files = vec![
        ("/usr/bin/rustc".into(), guest("rust")?),
        ("/usr/lib/rust/rustc.wasm".into(), fs::read(only_entry(&fetch(&RUSTC)?)?)?),
        (format!("{std}/self-contained/ure-start.o"), fs::read(crate::image::start_object()?)?),
    ];
    add(&mut f, &fetch(&RUST_STD)?, std, &|_| true)?;
    for n in ["Rust.txt", "LLVM.txt", "wasi-libc.txt"] { f.push((format!("/usr/share/licenses/rust/{n}"), fs::read(root().join("crates/xtask/licenses").join(n))?)); }
    Ok((Manifest {
        name: "rust".into(), version: "1.83.0-dev".into(), title: "Rust compiler (experimental)".into(),
        description: "Compiles Rust to WebAssembly programs, entirely in the browser. Needs the multithreaded build of URE, and the package clang for its linker. The compiler is a third-party build of Rust 1.83 for WebAssembly. No cargo and no procedural macros.".into(),
        license: "(MIT OR Apache-2.0) AND Apache-2.0 WITH LLVM-exception".into(), homepage: "https://github.com/oligamiq/rust_wasm".into(), ..Manifest::default()
    }, f))
}
fn clang(sdk: &Sdk) -> Res<(Manifest, Files)> {
    let (yowasp, sysroot, builtins) = (fetch(&CLANG)?.join("package/gen"), only_entry(&fetch(&SYSROOT)?)?, only_entry(&fetch(&BUILTINS)?)?);
    let resources = root().join("target/downloads/clang-resources");
    if !resources.exists() { fs::create_dir_all(&resources)?; run(Command::new("tar").arg("xf").arg(yowasp.join("llvm-resources.tar")).arg("-C").arg(&resources))?; }
    let mut f: Files = vec![("/usr/lib/llvm/llvm.wasm".into(), fs::read(yowasp.join("llvm.core.wasm"))?), ("/usr/lib/llvm/driver.wasm".into(), guest("cc")?)];
    for t in ["clang", "clang++", "wasm-ld"] { f.push((format!("/usr/lib/llvm/bin/{t}"), applet("/usr/lib/llvm/llvm.wasm"))); }
    // Many build scripts ask for GCC by name.
    for t in ["clang", "clang++", "cc", "c++", "gcc", "g++", "ld"] { f.push((format!("/usr/bin/{t}"), applet("/usr/lib/llvm/driver.wasm"))); }
    for t in ["wasm-ld", "addr2line", "ar", "c++filt", "dwarfdump", "nm", "objcopy", "objdump", "ranlib", "readobj", "size", "strip", "symbolizer"] {
        if t != "wasm-ld" { f.push((format!("/usr/bin/llvm-{t}"), applet("/usr/lib/llvm/llvm.wasm"))); }
        if !matches!(t, "dwarfdump" | "readobj" | "symbolizer") { f.push((format!("/usr/bin/{t}"), applet("/usr/lib/llvm/llvm.wasm"))); }
    }

    // Clang's own headers, without those for other processors. They are the top level of this directory and include a few
    // names that the C library has as well, which is why each gets its own place.
    let own = ["float.h", "inttypes.h", "iso646.h", "limits.h", "tgmath.h", "unwind.h", "varargs.h", "wasm_simd128.h", "module.modulemap"];
    add(&mut f, &resources.join("include"), "/usr/lib/clang/22/include", &|p| own.contains(&p) || (!p.contains('/') && (p.starts_with("std") || p.starts_with("__std"))))?;
    f.push(("/usr/lib/clang/22/lib/wasm32-unknown-wasip1/libclang_rt.builtins.a".into(), fs::read(builtins.join("wasm32-unknown-wasip1/libclang_rt.builtins.a"))?));
    // The libraries built with exceptions also serve code without them. The frozen C++03 headers are off by default.
    let (inc, lib) = (sysroot.join("include/wasm32-wasip1"), sysroot.join("lib/wasm32-wasip1"));
    add(&mut f, &inc, "/usr/include/wasm32-wasip1", &|p| !p.starts_with("eh/") && !p.starts_with("noeh/"))?;
    add(&mut f, &inc.join("eh/c++/v1"), "/usr/include/c++/v1", &|p| !p.starts_with("__cxx03/"))?;
    add(&mut f, &lib, "/usr/lib/wasm32-wasip1", &|p| !p.contains('/') && !p.ends_with(".so") && p != "libdl.a")?;
    // Its functions are in libure.a. The C library's own say that nothing can be loaded.
    f.push(("/usr/lib/wasm32-wasip1/libdl.a".into(), b"!<arch>\n".to_vec()));
    add(&mut f, &lib.join("eh"), "/usr/lib/wasm32-wasip1", &|p| p.ends_with(".a") && !p.contains('/') && p != "libunwind.a")?;
    add(&mut f, &crate::cxx::pic(sdk)?, "/usr/lib/wasm32-wasip1/pic", &|_| true)?;
    f.push(("/usr/lib/wasm32-wasip1/ure-start.o".into(), fs::read(crate::image::start_object()?)?));
    for t in ["wasip1", "linux-musl"] { f.push((format!("/usr/include/wasm32-{t}/ure.h"), fs::read(root().join("sdk/c/ure.h"))?)); }
    f.push(("/usr/share/ure/examples/paint.c".into(), fs::read(root().join("sdk/c/paint.c"))?));
    // OpenGL ES and EGL (ADR 0025). Their licences are in the headers.
    add(&mut f, &root().join("sdk/c/khronos"), "/usr/include", &|p| p.ends_with(".h"))?;
    f.push(("/usr/share/ure/examples/triangle.c".into(), fs::read(root().join("sdk/c/triangle.c"))?));
    for (name, from) in [("libure.a", "libure-only.a"), ("liburemain.a", "liburemain.a"), ("libc-all.a", "libc-all.a"), ("libunwind.a", "libunwind.a"), ("libffi.a", "libffi.a")] { f.push((format!("/usr/lib/wasm32-wasip1/{name}"), fs::read(sdk.ours.with_file_name(from))?)); }
    add(&mut f, &sdk.headers[0], "/usr/include/ure", &|_| true)?;
    // Programs for Linux (ADR 0032).
    f.extend(crate::musl::files(&lib.join("libsetjmp.a"))?);
    // Their C++ library. Its headers are those above, except for one with its choices.
    let cxx = crate::cxx::linux(&crate::musl::compiler()?)?;
    f.push(("/usr/include/wasm32-linux-musl/c++/v1/__config_site".into(), fs::read(cxx.join("include/c++/v1/__config_site"))?));
    for n in ["libc++.a", "libc++abi.a", "libunwind.a"] { f.push((format!("/usr/lib/wasm32-linux-musl/{n}"), fs::read(cxx.join("lib").join(n))?)); }
    for n in ["LLVM.txt", "wasi-libc.txt"] { f.push((format!("/usr/share/licenses/clang/{n}"), fs::read(root().join("crates/xtask/licenses").join(n))?)); }

    Ok((Manifest {
        name: "clang".into(), version: "22.1.6".into(), title: "C and C++ compiler (Clang, LLD)".into(),
        description: "Compiles C and C++ to WebAssembly programs, entirely in the browser. Includes the C library (wasi-libc) and the C++ library (libc++) with exceptions, from wasi-sdk 33, and the LLVM object file tools.".into(),
        license: "Apache-2.0 WITH LLVM-exception AND MIT AND BSD-2-Clause AND BSD-3-Clause AND CC0-1.0".into(), homepage: "https://github.com/YoWASP/clang".into(), ..Manifest::default()
    }, f))
}

#[cfg(test)]
mod tests {
    #[test]
    fn packages_do_not_tell_who_built_them() {
        let text = |t: &[u8]| { let mut f = vec![("/a".to_string(), t.to_vec())]; super::nameless(&mut f, "/home/somebody").unwrap(); f.remove(0).1 };
        assert_eq!(text(b"\0\x13/home/somebody/x.c\0/home/somebody"), b"\0\x13/usr/src/ure__/x.c\0/usr/src/ure__");
        assert_eq!(text(b"/home/somebod/home/som"), b"/home/somebod/home/som");
        let mut f = vec![("/a".to_string(), b"/root/x /".to_vec())];
        super::nameless(&mut f, "/root").unwrap(); assert_eq!(f[0].1, b"/usr//x /");
        super::nameless(&mut f, "/").unwrap(); super::nameless(&mut f, "").unwrap(); assert_eq!(f[0].1, b"/usr//x /");
    }
    #[test]
    fn packages_do_not_tell_it_in_compressed_files_either() {
        use std::io::{Read, Write};
        let gz = |b: &[u8]| { let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::best()); z.write_all(b).unwrap(); z.finish().unwrap() };
        let jar = |b: &[u8]| {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![])); let how = zip::write::SimpleFileOptions::default();
            z.start_file("META-INF/first", how).unwrap(); z.write_all(b"nothing").unwrap();
            z.start_file("b", how.compression_method(zip::CompressionMethod::Stored)).unwrap(); z.write_all(b).unwrap(); z.finish().unwrap().into_inner()
        };
        let plain = jar(b"plain");
        let mut f: Vec<(String, Vec<u8>)> = vec![("/a.rds".into(), gz(b"x/home/somebody/y")), ("/a.jar".into(), jar(&gz(b"/home/somebody"))), ("/b.jar".into(), plain.clone()), ("/broken".into(), b"PK\x03\x04 and \x1f\x8b".to_vec())];
        super::nameless(&mut f, "/home/somebody").unwrap();
        let un = |b: &[u8]| { let mut o = vec![]; flate2::read::MultiGzDecoder::new(b).read_to_end(&mut o).unwrap(); o };
        assert_eq!(un(&f[0].1), b"x/usr/src/ure__/y");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&f[1].1)).unwrap();
        assert_eq!(z.file_names().map(Result::unwrap).collect::<Vec<_>>(), ["META-INF/first", "b"]);
        let mut e = z.by_name("b").unwrap(); assert_eq!(e.compression(), zip::CompressionMethod::Stored);
        let mut b = vec![]; e.read_to_end(&mut b).unwrap(); assert_eq!(un(&b), b"/usr/src/ure__");
        assert_eq!((&f[2].1, &f[3].1[..]), (&plain, &b"PK\x03\x04 and \x1f\x8b"[..]));
    }
    #[test]
    fn a_tight_block_of_an_r_database_gets_slashes() {
        use std::io::{Read, Write};
        // Packed as well as it can be, and the name is in it already but for the first letter: another name needs more room.
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best()); z.write_all(b"-home/somebody /home/somebody").unwrap(); let packed = z.finish().unwrap();
        let mut f = vec![("/x.rdb".to_string(), [&29u32.to_be_bytes()[..], &packed].concat())]; let long = f[0].1.len();
        super::nameless(&mut f, "/home/somebody").unwrap(); assert_eq!(f[0].1.len(), long);
        let mut o = String::new(); flate2::read::ZlibDecoder::new(&f[0].1[4..]).read_to_string(&mut o).unwrap(); assert_eq!(o, "-home/somebody //////////////");
    }
    #[test]
    fn packages_do_not_tell_it_in_r_databases() {
        use std::io::{Read, Write};
        let block = |b: &[u8]| { let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast()); z.write_all(b).unwrap(); [&(b.len() as u32).to_be_bytes()[..], &z.finish().unwrap()].concat() };
        let text = |h: &str| (0..99).map(|i| format!("{i} {h}/file{} ", i % 7)).collect::<String>();
        let (one, two, three) = (block(b"first"), block(text("/home/somebody").as_bytes()), block(b"last"));
        let mut f = vec![("/x.rdb".to_string(), [&one[..], &two, &three].concat())];
        super::nameless(&mut f, "/home/somebody").unwrap();
        let read = |at: usize| { let mut o = String::new(); flate2::read::ZlibDecoder::new(&f[0].1[at + 4..]).read_to_string(&mut o).unwrap(); o };
        assert_eq!((read(0), read(one.len()), read(one.len() + two.len())), ("first".into(), text("/usr/src/ure__"), "last".into()));
    }
}

