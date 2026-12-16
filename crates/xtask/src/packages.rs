//! Optional packages (dist/*.urepkg), made from upstream releases that are pinned by hash.
use crate::{Res, image::guest, root, run};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

struct Source { url: &'static str, sha256: &'static str }
/// Clang, LLD and the LLVM tools as one WASI program, with Clang's own headers.
const CLANG: Source = Source { url: "https://registry.npmjs.org/@yowasp/clang/-/clang-22.0.0-git20695-13.tgz", sha256: "1fb5582be2ef27b0d2452ea5972b59bbc64b6cbbf99c33c4ac3510c60f3f56d6" };
/// The C and C++ libraries. Exceptions need the same LLVM release as the compiler: sdk 33 is the one with LLVM 22.
const SYSROOT: Source = Source { url: "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-33/wasi-sysroot-33.0%2Bm.tar.gz", sha256: "063bc1b56582b9923e08ac9b89e58789618d851763f01530b3ff20b9e5df0ca3" };
const BUILTINS: Source = Source { url: "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-33/libclang_rt-33.0%2Bm.tar.gz", sha256: "d3302760b78c8c50f2875650833b3584479131eab9ec2e6c72f7dfec26288be3" };

/// Downloads once, checks the hash, and unpacks into target/downloads.
fn fetch(s: &Source) -> Res<PathBuf> {
    let dir = root().join("target/downloads");
    let (file, out) = (dir.join(s.sha256), dir.join(format!("{}.d", s.sha256)));
    if out.exists() { return Ok(out); }
    fs::create_dir_all(&dir)?;
    if !file.exists() { println!("downloading {}", s.url); let part = file.with_extension("part"); run(Command::new("curl").args(["--fail", "--location", "--silent", "--show-error", "--output"]).arg(&part).arg(s.url))?; fs::rename(part, &file)?; }
    if pkg::hash(&fs::read(&file)?) != s.sha256 { fs::remove_file(&file)?; return Err(format!("{} does not have the expected hash", s.url).into()); }
    let part = out.with_extension("unpacking");
    fs::remove_dir_all(&part).ok(); fs::create_dir_all(&part)?;
    run(Command::new("tar").arg("xzf").arg(&file).arg("-C").arg(&part))?;
    fs::rename(part, &out)?;
    Ok(out)
}

/// Rust brings the linker for WebAssembly that Clang looks for.
fn linker() -> Res<PathBuf> {
    let out = Command::new(std::env::var("RUSTC").unwrap_or("rustc".into())).args(["--print", "sysroot"]).output()?;
    let lib = Path::new(String::from_utf8(out.stdout)?.trim()).join("lib/rustlib");
    for e in fs::read_dir(&lib)? { let p = e?.path().join("bin/gcc-ld"); if p.join("wasm-ld").exists() { return Ok(p); } }
    Err(format!("no wasm-ld in {}", lib.display()).into())
}
/// What building C for URE on this machine takes, in the layout the package gives it as well.
struct Sdk { headers: [PathBuf; 2], libraries: PathBuf, builtins: PathBuf, ours: PathBuf }
fn sdk() -> Res<Sdk> {
    let (sysroot, builtins) = (only_entry(&fetch(&SYSROOT)?)?, only_entry(&fetch(&BUILTINS)?)?);
    let (headers, dir) = ([root().join("sdk/libc/include"), sysroot.join("include/wasm32-wasip1")], root().join("target/system"));
    let (object, ours) = (dir.join("process.o"), dir.join("libure.a"));
    crate::image::start_object()?;
    run(Command::new("clang").args(["--target=wasm32-wasip1", "-O2", "-Wall", "-Werror", "-D_WASI_EMULATED_SIGNAL", "-nostdlibinc", "-isystem"]).arg(&headers[0]).arg("-isystem").arg(&headers[1]).arg("-c").arg(root().join("sdk/libc/process.c")).arg("-o").arg(&object))?;
    fs::remove_file(&ours).ok();
    run(Command::new("llvm-ar").arg("rcs").arg(&ours).arg(&object))?;
    Ok(Sdk { headers, libraries: sysroot.join("lib/wasm32-wasip1"), builtins: builtins.join("wasm32-unknown-wasip1/libclang_rt.builtins.a"), ours })
}

type Files = Vec<(String, Vec<u8>)>;
/// Adds a directory's files under `to`, as far as `want` accepts their relative paths.
fn add(files: &mut Files, from: &Path, to: &str, want: &dyn Fn(&str) -> bool) -> Res {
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
fn only_entry(dir: &Path) -> Res<PathBuf> { Ok(fs::read_dir(dir)?.next().ok_or("empty archive")??.path()) }
fn applet(target: &str) -> Vec<u8> { format!("#!ure-applet {target}\n").into_bytes() }

pub fn build() -> Res { save(clang()?) }
fn save((m, files): (Manifest, Files)) -> Res {
    let out = root().join("dist").join(format!("{}.urepkg", m.name));
    let b = pkg::pack(m, files)?;
    fs::create_dir_all(root().join("dist"))?;
    fs::write(&out, &b)?;
    println!("{} ({:.1} MB)", out.display(), b.len() as f64 / 1e6);
    Ok(())
}

fn clang() -> Res<(Manifest, Files)> {
    let (yowasp, sysroot, builtins) = (fetch(&CLANG)?.join("package/gen"), only_entry(&fetch(&SYSROOT)?)?, only_entry(&fetch(&BUILTINS)?)?);
    let resources = root().join("target/downloads/clang-resources");
    if !resources.exists() { fs::create_dir_all(&resources)?; run(Command::new("tar").arg("xf").arg(yowasp.join("llvm-resources.tar")).arg("-C").arg(&resources))?; }
    let mut f: Files = vec![("/usr/lib/llvm/llvm.wasm".into(), fs::read(yowasp.join("llvm.core.wasm"))?), ("/usr/lib/llvm/driver.wasm".into(), guest("cc")?)];
    for t in ["clang", "clang++", "wasm-ld"] { f.push((format!("/usr/lib/llvm/bin/{t}"), applet("/usr/lib/llvm/llvm.wasm"))); }
    for t in ["clang", "clang++", "cc", "c++"] { f.push((format!("/usr/bin/{t}"), applet("/usr/lib/llvm/driver.wasm"))); }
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
    add(&mut f, &lib, "/usr/lib/wasm32-wasip1", &|p| !p.contains('/') && !p.ends_with(".so"))?;
    add(&mut f, &lib.join("eh"), "/usr/lib/wasm32-wasip1", &|p| p.ends_with(".a") && !p.contains('/'))?;
    f.push(("/usr/lib/wasm32-wasip1/ure-start.o".into(), fs::read(crate::image::start_object()?)?));
    f.push(("/usr/include/wasm32-wasip1/ure.h".into(), fs::read(root().join("sdk/c/ure.h"))?));
    f.push(("/usr/share/ure/examples/paint.c".into(), fs::read(root().join("sdk/c/paint.c"))?));
    let sdk = sdk()?;
    f.push(("/usr/lib/wasm32-wasip1/libure.a".into(), fs::read(&sdk.ours)?));
    add(&mut f, &sdk.headers[0], "/usr/include/ure", &|_| true)?;
    for n in ["LLVM.txt", "wasi-libc.txt"] { f.push((format!("/usr/share/licenses/clang/{n}"), fs::read(root().join("crates/xtask/licenses").join(n))?)); }

    Ok((Manifest {
        name: "clang".into(), version: "22.1.6".into(), title: "C and C++ compiler (Clang, LLD)".into(),
        description: "Compiles C and C++ to WebAssembly programs, entirely in the browser. Includes the C library (wasi-libc) and the C++ library (libc++) with exceptions, from wasi-sdk 33, and the LLVM object file tools.".into(),
        license: "Apache-2.0 WITH LLVM-exception AND MIT AND BSD-2-Clause AND BSD-3-Clause AND CC0-1.0".into(), homepage: "https://github.com/YoWASP/clang".into(), ..Manifest::default()
    }, f))
}
