//! CPython, as one program for URE with its standard library, pip, and what pip needs to build packages (ADR 0017).
use crate::{Res, packages::{Files, Sdk, Source, add, applet, download, fetch, linker, only_entry}, root, run, stack, unix::{BINARYEN, contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{collections::BTreeSet, fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::Command};

const PYTHON: Source = Source { url: "https://www.python.org/ftp/python/3.15.3/Python-3.15.3.tar.xz", sha256: "56662f9aa410e0477977b21dcda5f81884e5e0083c915e7259d2f4ccde4fb1a8" };
pub const ZLIB: Source = Source { url: "https://zlib.net/fossils/zlib-1.4.tar.gz", sha256: "02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584" };
pub const BZIP2: Source = Source { url: "https://sourceware.org/pub/bzip2/bzip2-1.0.8.tar.gz", sha256: "ab5a03176ee106d3f0fa90e381da478ddae405918153cca248e682cd0c4a2269" };
pub const XZ: Source = Source { url: "https://github.com/tukaani-project/xz/releases/download/v5.8.5/xz-5.8.5.tar.gz", sha256: "7393bd41ebac79c9817547f27b599a55db5574978f5902453f5a9e6665fec789" };
pub const SQLITE: Source = Source { url: "https://www.sqlite.org/2026/sqlite-amalgamation-3550000.zip", sha256: "c3408626159420e3096ff78825648787eb92e3e1250ecbae1ea096cfeb1fd782" };
/// What source archives name as their build system, and pytest. pip finds them in /usr/share/python-wheels.
const WHEELS: [(&str, Source); 13] = [
    ("setuptools-84.2.1-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/ef/55/6dc6d6bb953bdfc52519a0059592c52b6e3b8ad51cf8256dffceb55b0610/setuptools-84.2.1-py3-none-any.whl", sha256: "ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2" }),
    ("wheel-0.48.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/2e/29/69cfbb602cd91690c55d38ba9fe53e6a7e76a6fa647bf38f19c138d25449/wheel-0.48.0-py3-none-any.whl", sha256: "3217dcc807155e45db462d7ef2431f5ddda0d7273b700d05a67b271ceb1287ab" }),
    ("packaging-26.4-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/ba/7b/5504f91c9c2733f693d7759e50ede5d27119d4da7e5836c46d3b5ff81d56/packaging-26.4-py3-none-any.whl", sha256: "81383611a09c1bc0b08b76e0fd5829d7c6824c65b27a6aee339da133f4233ea2" }),
    ("flit_core-4.2.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/d9/f0/e546c28b937f094b354ca29b9060c5f1dd5043a332b2905049a51420b7a2/flit_core-4.2.0-py3-none-any.whl", sha256: "2bee22dc8ba89c2e35b4e1ad575e596aac945c85672dd8f3cad21b629036e044" }),
    ("hatchling-1.33.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/32/64/4afe5dd77b2939a93e8c9513f8082dbd049ecba9c1484a379a0f6ae29d6b/hatchling-1.33.0-py3-none-any.whl", sha256: "415290b84f464d2884303fca8974d38e7b85579069fab02a15db0828fbb1446d" }),
    ("pathspec-1.1.1-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/f1/d9/7fb5aa316bc299258e68c73ba3bddbc499654a07f151cba08f6153988714/pathspec-1.1.1-py3-none-any.whl", sha256: "a00ce642f577bf7f473932318056212bc4f8bfdf53128c78bbd5af0b9b20b189" }),
    ("pluggy-1.7.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/40/9e/2b38731e0fc536806f16490e1a12d7f0dc2a1235aa8cc07bcc75416a7daa/pluggy-1.7.0-py3-none-any.whl", sha256: "7dd7b0d8832ba3cb632c306926ded123429211b83641b35dc5c41ad2d34f9bec" }),
    ("trove_classifiers-2026.9.21.13-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/30/81/0da8afb52a71d0a4f2bd3152357b1a441e393b286374802b9d3addab4ab5/trove_classifiers-2026.9.21.13-py3-none-any.whl", sha256: "8b1ff4f9c191b1040b71c37f1e445ab99732911e3cd91de52838453a854d7a17" }),
    ("poetry_core-2.5.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/b7/25/7ed0a2ea4fe12f7fd0394387b5debbcd6fdbd06e5ac9daab96ba11471da8/poetry_core-2.5.0-py3-none-any.whl", sha256: "98ee465b66f7e14bb9fbe68fb5e00d0cff184f036993ec94610ae4b5612f3add" }),
    ("editables-0.6-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/cc/0e/d095533037fc9468f947b19f2da53f869804632b508808de41e86e801797/editables-0.6-py3-none-any.whl", sha256: "d70e4698078a1d033e7786d9c64e5be070d058a67c21417024d38a58ac20aa43" }),
    ("pytest-9.2.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/51/39/1f5d8c8877a0fa327db959c19341d4be61660de1ab6b7391f9eb805bcd67/pytest-9.2.0-py3-none-any.whl", sha256: "07acdcf88ec174f907dc01af70bf52d49b014bbab03faeeade31c96b18c2e588" }),
    ("iniconfig-2.3.1-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/56/43/4ca9e49d27a1fcf6bece6f6aec0ea46bb9112489b93d4b688fb415457bdb/iniconfig-2.3.1-py3-none-any.whl", sha256: "9121e2c1fdb355232495be3194c8dfe87ccc2d5dee45947b78e68f499790d7a7" }),
    ("pygments-2.21.0-py3-none-any.whl", Source { url: "https://files.pythonhosted.org/packages/71/46/17f022dd3e953bf20a04a028a21ec746d942f8d2af30fa0f124fa0e6a684/pygments-2.21.0-py3-none-any.whl", sha256: "2363c69b61c4a97c838da3b130dcd6468f4848992b21a82f2a63ec34377137d9" }),
];

/// A compiler as the build of Python wants it: one command that also links programs that load libraries, and libraries.
fn cc() -> Res<(PathBuf, Vec<u8>)> {
    let (sdk, ld, start) = (Sdk::get()?, linker()?, crate::image::start_object()?);
    let ours = sdk.ours.parent().expect("target/system").to_path_buf();
    // Libraries that Python loads find the functions of the C library in Python.
    let archives = ["libsetjmp.a", "libwasi-emulated-signal.a", "libwasi-emulated-process-clocks.a", "libc.a"].map(|n| sdk.libraries.join(n)).into_iter().chain([ours.join("libure-only.a")]);
    let names = Command::new("llvm-nm").args(["--defined-only", "--extern-only", "--just-symbol-name", "--quiet"]).args(archives).output()?;
    let names: BTreeSet<String> = String::from_utf8(names.stdout)?.lines().filter(|l| !l.is_empty() && !l.ends_with(':') && !l.contains(' ')).map(|l| format!("--export-if-defined={l}\n")).collect();
    let exports = ours.join("python-exports");
    fs::write(&exports, names.into_iter().collect::<String>())?;
    let script = format!(r#"#!/bin/sh
for a; do case $a in -c|-E|-S|-M|-MM) compile=1;; -shared) shared=1;; -rdynamic) dynamic=1;; esac; done
set -- --target=wasm32-wasip1 -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_WASI_EMULATED_MMAN -D_GNU_SOURCE -matomics -nostdlibinc -isystem '{h0}' -isystem '{h1}' "$@"
[ "$compile" ] && exec clang "$@"
set -- -B '{ld}' --ld-path='{ld}/wasm-ld' -nostdlib "$@" -x none
[ "$shared" ] && exec clang -Wl,--experimental-pic -Wl,--unresolved-symbols=import-dynamic "$@" '{rt}'
set -- -Wl,--stack-first -Wl,--export=__stack_pointer '{lib}/crt1-command.o' '{start}' "$@" -L'{lib}' -L'{ours}'
[ "$dynamic" ] && exec clang -Wl,--export-dynamic,--export-table,--export-if-defined=__tls_base,--growable-table,--allow-multiple-definition,@'{exports}' "$@" -Wl,--whole-archive -lure-only -lsetjmp -lwasi-emulated-signal -lwasi-emulated-process-clocks -lc-all -Wl,--no-whole-archive -luremain -lc-printscan-long-double -lc '{rt}'
exec clang "$@" '{ours}/libure.a' -lc-printscan-long-double -lwasi-emulated-signal -lwasi-emulated-process-clocks -lc '{rt}'
"#, h0 = sdk.headers[0].display(), h1 = sdk.headers[1].display(), ld = ld.display(), rt = sdk.builtins.display(), lib = sdk.libraries.display(), start = start.display(), ours = ours.display(), exports = exports.display());
    let at = ours.join("python-cc");
    fs::write(&at, &script)?;
    fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
    let version = Command::new("clang").arg("--version").output()?.stdout;
    Ok((at, [script.into_bytes(), version, contents(&root().join("sdk/libc"))?, fs::read(root().join("tools/ure-start.c"))?].concat()))
}
/// Runs a step of a build, and shows what it printed only when it fails.
pub fn quiet(c: &mut Command, dir: &Path) -> Res {
    let o = c.current_dir(dir).output()?;
    if o.status.success() { return Ok(()); }
    let tail = |b: &[u8]| { let s = String::from_utf8_lossy(b); let from = s.len().saturating_sub(6000); s[s.ceil_char_boundary(from)..].to_string() };
    Err(format!("{c:?}:\n{}{}", tail(&o.stdout), tail(&o.stderr)).into())
}
fn make(dir: &Path, args: &[&str]) -> Res { quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)).args(args), dir) }

/// The same Python for this computer: building one for another system takes one that runs here.
fn host() -> Res<PathBuf> {
    Ok(kept("python-host", &[PYTHON.sha256.as_bytes()], |dir| {
        unpack(&PYTHON, dir)?;
        let source = only_entry(dir)?;
        quiet(Command::new("./configure").arg(format!("--prefix={}", dir.join("usr").display())).arg("--with-ensurepip=no").arg("--disable-test-modules"), &source)?;
        make(&source, &[])?;
        make(&source, &["install"])?;
        Ok(fs::remove_dir_all(&source)?)
    })?.join("usr/bin/python3"))
}
/// zlib, bzip2, xz and SQLite: include/, lib/ and licenses/.
fn libraries(cc: &(PathBuf, Vec<u8>)) -> Res<PathBuf> {
    kept("python-libraries", &[ZLIB.sha256.as_bytes(), BZIP2.sha256.as_bytes(), XZ.sha256.as_bytes(), SQLITE.sha256.as_bytes(), &cc.1, include_bytes!("python.rs")], |dir| {
        for d in ["include", "lib", "licenses"] { fs::create_dir_all(dir.join(d))?; }
        let source = |name: &str, s: &Source| -> Res<PathBuf> { let d = dir.join(name); fs::create_dir(&d)?; unpack(s, &d)?; only_entry(&d) };
        let tools = |c: &mut Command| { c.env("CC", &cc.0).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib"); };
        let keep = |from: &Path, files: &[(&str, &str)]| -> Res { for (a, b) in files { fs::copy(from.join(a), dir.join(b))?; } Ok(()) };

        let z = source("zlib", &ZLIB)?;
        let mut c = Command::new("./configure"); tools(&mut c);
        quiet(c.env("CHOST", "wasm32").env("CFLAGS", "-O2").arg("--static"), &z)?;
        make(&z, &["libz.a"])?;
        keep(&z, &[("zlib.h", "include/zlib.h"), ("zconf.h", "include/zconf.h"), ("libz.a", "lib/libz.a"), ("LICENSE", "licenses/zlib.txt")])?;

        let b = source("bzip2", &BZIP2)?;
        make(&b, &["libbz2.a", &format!("CC={}", cc.0.display()), "AR=llvm-ar", "RANLIB=llvm-ranlib", "CFLAGS=-O2 -D_FILE_OFFSET_BITS=64"])?;
        keep(&b, &[("bzlib.h", "include/bzlib.h"), ("libbz2.a", "lib/libbz2.a"), ("LICENSE", "licenses/bzip2.txt")])?;

        let x = source("xz", &XZ)?;
        let mut c = Command::new("./configure"); tools(&mut c);
        quiet(c.env("CFLAGS", "-O2").args(["--host=wasm32-wasi", "--disable-shared", "--enable-static", "--disable-threads", "--disable-xz", "--disable-xzdec", "--disable-lzmadec", "--disable-lzmainfo", "--disable-scripts", "--disable-doc", "--disable-nls"]), &x)?;
        make(&x, &[])?;
        keep(&x, &[("src/liblzma/.libs/liblzma.a", "lib/liblzma.a"), ("src/liblzma/api/lzma.h", "include/lzma.h"), ("COPYING.0BSD", "licenses/xz.txt")])?;
        run(Command::new("cp").arg("-r").arg(x.join("src/liblzma/api/lzma")).arg(dir.join("include/lzma")))?;

        // Its file locks and memory maps are URE's. Journals in shared memory (WAL) need memory that processes share.
        let s = dir.join("sqlite"); fs::create_dir(&s)?;
        run(Command::new("unzip").arg("-q").arg(download(SQLITE.url, SQLITE.sha256)?).arg("-d").arg(&s))?;
        let s = only_entry(&s)?;
        quiet(Command::new(&cc.0).args(["-O2", "-DSQLITE_DEFAULT_UNIX_VFS=\"unix\"", "-DSQLITE_OMIT_LOAD_EXTENSION", "-DSQLITE_THREADSAFE=1", "-DSQLITE_ENABLE_FTS5", "-DSQLITE_ENABLE_MATH_FUNCTIONS", "-DSQLITE_ENABLE_RTREE", "-DSQLITE_OMIT_WAL", "-c", "sqlite3.c", "-o", "sqlite3.o"]), &s)?;
        quiet(Command::new("llvm-ar").args(["rcs", "libsqlite3.a", "sqlite3.o"]), &s)?;
        keep(&s, &[("sqlite3.h", "include/sqlite3.h"), ("sqlite3ext.h", "include/sqlite3ext.h"), ("libsqlite3.a", "lib/libsqlite3.a")])?;
        for d in ["zlib", "bzip2", "xz", "sqlite"] { fs::remove_dir_all(dir.join(d))?; }
        Ok(())
    })
}

/// files/ is what the package puts into URE; tests/ has CPython's own tests for tests/python/run.mjs.
fn python_files() -> Res<PathBuf> {
    let ours = root().join("sdk/python");
    let (cc, host) = (cc()?, host()?);
    let (libs, tls) = (libraries(&cc)?, crate::tls::openssl(&cc)?);
    let hashes: String = WHEELS.iter().map(|w| w.1.sha256).collect();
    kept("python", &[PYTHON.sha256.as_bytes(), hashes.as_bytes(), libs.as_os_str().as_encoded_bytes(), tls.as_os_str().as_encoded_bytes(), &contents(&ours)?, &cc.1, include_bytes!("python.rs"), include_bytes!("stack.rs")], |dir| {
        unpack(&PYTHON, dir)?;
        let (source, build, installed, files) = (only_entry(dir)?, dir.join("build"), dir.join("installed"), dir.join("files"));
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        fs::create_dir(&build)?;
        let (include, lib) = (format!("-I{}", libs.join("include").display()), format!("-L{}", libs.join("lib").display()));
        let mut c = Command::new(source.join("configure"));
        for (k, v) in [("CFLAGS", &*include), ("LDFLAGS", &lib), ("ZLIB_CFLAGS", &include), ("ZLIB_LIBS", "-lz"), ("BZIP2_CFLAGS", &include), ("BZIP2_LIBS", "-lbz2"), ("LIBLZMA_CFLAGS", &include), ("LIBLZMA_LIBS", "-llzma"),
            ("LIBSQLITE3_CFLAGS", &include), ("LIBSQLITE3_LIBS", "-lsqlite3"), ("LINKFORSHARED", "-rdynamic"), ("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("HOSTRUNNER", "false"), ("PKG_CONFIG", "false")] { c.env(k, v); }
        quiet(c.env("CC", &cc.0).env("CONFIG_SITE", ours.join("config.site")).arg(format!("--with-build-python={}", host.display()))
            .args(["--host=wasm32-wasip1", "--build=x86_64-pc-linux-gnu", "--prefix=/usr", "--disable-test-modules", "--with-ensurepip=no", "--enable-wasm-dynamic-linking"]).arg(format!("--with-openssl={}", tls.display())), &build)?;
        make(&build, &[])?;
        make(&build, &["install", &format!("DESTDIR={}", installed.display())])?;

        let (linked, program) = (build.join("python.wasm"), dir.join("optimized.wasm"));
        // Otherwise the optimizer takes the place of thread-local variables for a constant.
        let mut wasm = fs::read(&linked)?;
        usi::module::own_variables(&mut wasm);
        fs::write(&linked, &wasm)?;
        let features = ["threads", "bulk-memory", "bulk-memory-opt", "mutable-globals", "sign-ext", "nontrapping-float-to-int", "multivalue", "reference-types"].map(|f| format!("--enable-{f}"));
        run(Command::new(only_entry(&fetch(&BINARYEN)?)?.join("bin/wasm-opt")).args(features).args(["-O2", "--strip-debug"]).arg(&linked).arg("-o").arg(&program))?;

        let wheels = dir.join("wheels");
        fs::create_dir(&wheels)?;
        for (name, s) in &WHEELS { fs::copy(download(s.url, s.sha256)?, wheels.join(name))?; }
        let pip = fs::read_dir(source.join("Lib/ensurepip/_bundled"))?.next().ok_or("CPython without pip")??.path();
        run(Command::new(&host).arg("-I").arg(ours.join("pack.py")).args([&installed, &root(), &pip, &ours.join("pip.patch"), &ours.join("pip.conf"), &wheels, &files]))?;
        fs::write(files.join("usr/bin/python3.15"), stack::show_frames(&fs::read(&program)?)?)?;

        let licenses = files.join("usr/share/licenses/python");
        fs::create_dir_all(&licenses)?;
        fs::copy(source.join("LICENSE"), licenses.join("LICENSE"))?;
        // The licences of what CPython itself contains: expat, HACL*, mimalloc and others.
        fs::copy(source.join("Doc/license.rst"), licenses.join("incorporated-software.rst"))?;
        fs::copy(root().join("crates/xtask/licenses/wasi-libc.txt"), licenses.join("wasi-libc.txt"))?;
        for e in fs::read_dir(libs.join("licenses"))? { let e = e?; fs::copy(e.path(), licenses.join(e.file_name()))?; }
        fs::copy(tls.join("LICENSE.txt"), licenses.join("openssl.txt"))?;
        fs::rename(source.join("Lib/test"), dir.join("test"))?;
        fs::remove_file(&program)?;
        for d in [&source, &build, &installed, &wheels] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}
pub fn python() -> Res<(Manifest, Files)> {
    let dir = python_files()?;
    let mut f = vec![];
    add(&mut f, &dir.join("files"), "", &|_| true)?;
    for n in ["python", "python3"] { f.push((format!("/usr/bin/{n}"), applet("/usr/bin/python3.15"))); }
    Ok((Manifest {
        name: "python".into(), version: "3.15.3".into(), title: "Python".into(),
        description: "CPython with its standard library and pip. Also contains OpenSSL, SQLite, zlib, bzip2 and xz, the build systems that source packages use, and pytest.".into(),
        license: "PSF-2.0".into(), homepage: "https://www.python.org/".into(), ..Manifest::default()
    }, f))
}
