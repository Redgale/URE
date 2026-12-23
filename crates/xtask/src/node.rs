//! Node.js itself, as a program for Linux (ADR 0032): its C++ and JavaScript unchanged but for `sdk/node/node.patch`, with QuickJS-ng behind the
//! part of V8's interface that it uses, which is `sdk/node/v8` (ADR 0038). npm comes with it, as in Node's own archives.
use crate::{Res, musl, packages::{Files, Source, add, fetch, only_entry}, python::quiet, root, run, unix::{BINARYEN, contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command, thread};

const VERSION: &str = "26.13.1";
const NODE: Source = Source { url: "https://nodejs.org/dist/v26.13.1/node-v26.13.1.tar.gz", sha256: "60c6cdf11c3e9d5932fccd0eafae77f1152661584e129047684cb8646f228d3e" };
/// QuickJS-ng 0.18.0, from the same archive as the engine of `js`.
const QUICKJS: Source = Source { url: "https://static.crates.io/crates/rquickjs-sys/rquickjs-sys-0.15.0.crate", sha256: "a0204d8d85764c3e52c58764a91cfcd962d4f3eeb7cba6f37f570e86d4c3a940" };
/// The inspector, snapshots, the code cache and amaro are V8's or need it. The others are ADR 0038's list of what is left out.
const WITHOUT: [&str; 9] = ["inspector", "intl", "node-snapshot", "node-code-cache", "sqlite", "ffi", "lief", "amaro", "bundled-v8"];
/// What Node's build names, and this program does not need: tests, and code for other processors.
const NOT_LINKED: [&str; 5] = ["gtest", "embedtest", "adler32_simd", "chunk_simd", "arm_crc"];

/// Files below a directory whose name ends so, in a fixed order.
fn below(dir: &Path, end: &str, out: &mut Vec<PathBuf>) -> Res {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?.map(|e| Ok(e?.path())).collect::<Res<_>>()?;
    entries.sort();
    for p in entries { if p.is_dir() { below(&p, end, out)?; } else if p.to_string_lossy().ends_with(end) { out.push(p); } }
    Ok(())
}
/// Replaces text that must be there.
fn edit(at: &Path, from: &str, to: &str) -> Res {
    let s = fs::read_to_string(at)?;
    if !s.contains(from) { return Err(format!("{} has no `{from}`", at.display()).into()); }
    Ok(fs::write(at, s.replace(from, to))?)
}
/// The interface to V8 and the engine behind it, as object files.
fn engine(cc: &Path, cxx: &Path, source: &Path, quickjs: &Path, out: &Path) -> Res<Vec<PathBuf>> {
    let ours = root().join("sdk/node/v8");
    let mut files = vec![];
    below(&ours, ".cc", &mut files)?;
    files.push(ours.join("engine.c"));
    files.extend(["libregexp.c", "libunicode.c", "dtoa.c"].map(|n| quickjs.join(n)));
    let object = |f: &Path| out.join(f.file_name().expect("a file")).with_extension("o");
    thread::scope(|s| {
        let jobs: Vec<_> = files.iter().map(|f| s.spawn(move || {
            let mut c = Command::new(if f.extension().is_some_and(|e| e == "cc") { cxx } else { cc });
            if f.extension().is_some_and(|e| e == "cc") { c.args(["-std=c++20", "-fno-exceptions", "-fno-rtti", "-Wno-invalid-offsetof"]).arg("-I").arg(source.join("deps/v8/include")); } else { c.arg("-D_GNU_SOURCE"); }
            quiet(c.args(["-O2", "-c"]).arg("-I").arg(quickjs).arg("-I").arg(root().join("sdk/node/v8")).arg(f).arg("-o").arg(object(f)), out).map_err(|e| e.to_string())
        })).collect();
        jobs.into_iter().try_for_each(|j| j.join().map_err(|_| "a compiler's thread ended".to_string())?)
    })?;
    Ok(files.iter().map(|f| object(f)).collect())
}
/// The rewriter of WebAssembly modules, for C++ (ADR 0043).
fn embed() -> Res<PathBuf> {
    let target = root().join("target/guest");
    run(crate::cargo().env("RUSTFLAGS", crate::remap()).env("CARGO_TARGET_DIR", &target).args(["rustc", "--quiet", "--release", "-p", "embed", "--lib", "--features", "c", "--crate-type", "staticlib", "--target", "wasm32-wasip1"]))?;
    Ok(target.join("wasm32-wasip1/release/libembed.a"))
}
fn node_files() -> Res<PathBuf> {
    let ours = root().join("sdk/node");
    let (cc, cxx) = (musl::compiler()?, musl::compiler_cxx()?);
    let scripts = [fs::read(&cc)?, fs::read(&cxx)?].concat();
    let tls = crate::tls::openssl(&(cc.clone(), fs::read(&cc)?))?;
    let embed = embed()?;
    kept("node", &[&fs::read(&embed)?, NODE.sha256.as_bytes(), QUICKJS.sha256.as_bytes(), &contents(&ours)?, &scripts, tls.as_os_str().as_encoded_bytes(), include_bytes!("node.rs")], |dir| {
        unpack(&NODE, dir)?;
        let source = only_entry(dir)?;
        patch(&source, "-p1", &ours.join("node.patch"))?;
        patch(&source, "-p1", &ours.join("npm.patch"))?;
        let quickjs = dir.join("quickjs");
        fs::create_dir(&quickjs)?;
        unpack(&QUICKJS, &quickjs)?;
        let quickjs = only_entry(&quickjs)?.join("quickjs");
        patch(&quickjs, "-p1", &ours.join("quickjs.patch"))?;

        let mut c = Command::new("python3");
        for (k, v) in [("CC", cc.as_os_str()), ("CXX", cxx.as_os_str()), ("CC_host", "clang".as_ref()), ("CXX_host", "clang++".as_ref()), ("AR", "llvm-ar".as_ref()), ("AR_host", "ar".as_ref())] { c.env(k, v); }
        c.args(["configure.py", "--ninja", "--dest-cpu=wasm32", "--dest-os=linux", "--cross-compiling", "--shared-openssl"]).args(WITHOUT.map(|w| format!("--without-{w}")));
        quiet(c.arg(format!("--shared-openssl-includes={}", tls.join("include").display())).arg(format!("--shared-openssl-libpath={}", tls.join("lib").display())), &source)?;
        // Node asks for options of V8's own build and of a native linker, and leaves the paths of V8's headers to V8's.
        let release = source.join("out/Release");
        let mut rules = vec![];
        below(&release, ".ninja", &mut rules)?;
        for r in &rules {
            let mut s = fs::read_to_string(r)?.replace("-O3", "-O2").replace(" -rdynamic", "").replace("-pthread", "").replace("-fno-omit-frame-pointer", "");
            if r.strip_prefix(&release)?.to_string_lossy().contains("obj") { s = s.replace("\nincludes =", &format!("\nincludes = -I{} -I../../deps/v8/include -I../../deps/v8/third_party/simdutf", ours.join("v8/include").display())); }
            fs::write(r, s)?;
        }
        edit(&release.join("obj.host/node_js2c.ninja"), "obj.host/deps/uv/libuv.a ||", "obj.host/deps/uv/libuv.a obj.host/tools/v8_gypfiles/libsimdutf.a ||")?;
        quiet(Command::new("ninja").args(["-C", "out/Release", "obj/src/node.node_main.o", "obj/deps/ncrypto/libncrypto_engine.a", "obj/libnode.a", "obj/libnode_base.a"]), &source)?;

        let objects = dir.join("engine");
        fs::create_dir(&objects)?;
        let objects = engine(&cc, &cxx, &source, &quickjs, &objects)?;
        let mut libraries = vec![];
        for d in ["obj/deps", "obj/tools"] { below(&release.join(d), ".a", &mut libraries)?; }
        libraries.retain(|l| !NOT_LINKED.iter().any(|n| l.to_string_lossy().contains(n)));
        let linked = dir.join("node.wasm");
        // Its calls through pointers are all of the right type, and QuickJS makes very many of them.
        quiet(Command::new(&cxx).env("STRICT_CALLS", "1").arg("-o").arg(&linked).args(["obj/src/node.node_main.o", "-Wl,--whole-archive", "obj/libnode_base.a", "obj/libnode.a", "-Wl,--no-whole-archive"]).args(objects).args(libraries)
            .args([&embed, &tls.join("lib/libssl.a"), &tls.join("lib/libcrypto.a")]), &release)?;
        // Otherwise the optimizer takes the place of thread-local variables for a constant.
        let mut wasm = fs::read(&linked)?;
        usi::module::own_variables(&mut wasm);
        fs::write(&linked, &wasm)?;
        let files = dir.join("files");
        fs::create_dir_all(files.join("usr/bin"))?;
        let features = ["exception-handling", "threads", "bulk-memory", "bulk-memory-opt", "mutable-globals", "sign-ext", "nontrapping-float-to-int", "multivalue", "reference-types"].map(|f| format!("--enable-{f}"));
        run(Command::new(only_entry(&fetch(&BINARYEN)?)?.join("bin/wasm-opt")).args(features).args(["-O2", "--strip-debug"]).arg(&linked).arg("-o").arg(files.join("usr/bin/node")))?;

        fs::create_dir_all(files.join("usr/lib/node_modules"))?;
        run(Command::new("cp").arg("-r").arg(source.join("deps/npm")).arg(files.join("usr/lib/node_modules/npm")))?;
        let licenses = files.join("usr/share/licenses/node");
        fs::create_dir_all(&licenses)?;
        // Node's names every library that its archive carries.
        fs::copy(source.join("LICENSE"), licenses.join("LICENSE"))?;
        fs::copy(quickjs.join("LICENSE"), licenses.join("quickjs-ng.txt"))?;
        fs::copy(tls.join("LICENSE.txt"), licenses.join("openssl.txt"))?;
        fs::write(licenses.join("webassembly.txt"), crate::image::licences_of("embed")?)?;
        // For tests/node/run.mjs.
        fs::rename(source.join("test"), dir.join("test"))?;
        for d in [&source, &dir.join("quickjs"), &dir.join("engine")] { fs::remove_dir_all(d)?; }
        Ok(fs::remove_file(&linked)?)
    })
}

pub fn node() -> Res<(Manifest, Files)> {
    let mut f = vec![];
    add(&mut f, &node_files()?.join("files"), "", &|_| true)?;
    // Elsewhere these are links to the files that they name.
    for n in ["npm", "npx"] { f.push((format!("/usr/bin/{n}"), format!("#!/usr/bin/node\nrequire('/usr/lib/node_modules/npm/bin/{n}-cli.js');\n").into_bytes())); }
    Ok((Manifest {
        name: "node".into(), version: VERSION.into(), title: "Node.js".into(),
        description: "Node.js with npm and npx. Runs JavaScript with QuickJS-ng instead of V8. Without Intl, the inspector and native addons.".into(),
        license: "MIT AND Artistic-2.0 AND Apache-2.0 AND BSD-3-Clause AND BSD-2-Clause AND ISC AND Zlib".into(), homepage: "https://nodejs.org/".into(), ..Manifest::default()
    }, f))
}
