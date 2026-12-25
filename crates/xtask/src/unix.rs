//! Bash, and the text tools that scripts expect. Both call `fork`, for which Binaryen prepares them (ADR 0014).
use crate::{Res, packages::{Files, Sdk, Source, applet, fetch, only_entry}, root, run};
use pkg::Manifest;
use std::{fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::Command};

const BASH: Source = Source { url: "https://ftp.gnu.org/gnu/bash/bash-5.3.tar.gz", sha256: "0d5cd86965f869a26cf64f4b71be7b96f90a3ba8b3d74e27e8e9d9d5550f31ba" };
/// The official patches bash53-001 and so on.
const BASH_PATCHES: [&str; 20] = [
    "1f608434364af86b9b45c8b0ea3fb3b165fb830d27697e6cdfc7ac17dee3287f",
    "e385548a00130765ec7938a56fbdca52447ab41fabc95a25f19ade527e282001",
    "f245d9c7dc3f5a20d84b53d249334747940936f09dc97e1dcb89fc3ab37d60ed",
    "9591d245045529f32f0812f94180b9d9ce9023f5a765c039b852e5dfc99747d0",
    "cca1ef52dbbf433bc98e33269b64b2c814028efe2538be1e2c9a377da90bc99d",
    "29119addefed8eff91ae37fd51822c31780ee30d4a28376e96002706c995ff10",
    "c0976bbfffa1453c7cfdd62058f206a318568ff2d690f5d4fa048793fa3eb299",
    "097cd723cbfb8907674ac32214063a3fd85282657ec5b4e544d2c0f719653fb4",
    "eee30fe78a4b0cb2fe20e010e00308899cfc613e0774ebb3c8557a1552f24f8c",
    "cf76f1cce2ea300c18bff9f002d21f280cc931acd17c28518110b93fe6e72569",
    "0298df8f5ea2a31d3be43ed7d269c5b3c7c342dd5b570bea7f64d66dcbbe7531",
    "d71379b39bebaedaf123414414e77fb458a0a43b9ad3116594c6df7ca6754573",
    "042f9cda967e24bf4211944697441e93d06ff42b4b998629a98a1b249279f200",
    "bd4360b401d38507e358783dcad8536a99c6789f0d3a5bd0cfb8c4a34144696c",
    "55b79ceee2fc27f6767eed697e939a7eb2fe2a28c01556bd75f18d581014f46e",
    "9ea29b266b7d24cb34d0ff3f1c4631e4d527bfe2d1ef15d17cdb924bf31ef767",
    "443b927b45c1558ca72052410f8b8f6e5152b617ed707061a2781d4375b0d1c3",
    "ae715d76c50341d7d7095e9a8d2eeed1ca9546152c2ac7289206f90cf30ac697",
    "a25c581e4d0057dea3833918438a930e2e86ee4c6dc17fe15267b7f04cbc4e3d",
    "df217ed3a9122aa2286d9b67bbe348661b6a9db262b580c29150dae55d532896",
];
/// Grep, sed, awk, find, tar, diff and so on as one program.
const TOYBOX: Source = Source { url: "https://landley.net/toybox/downloads/toybox-0.8.15.tar.gz", sha256: "44e2bab43dfe2c171743297631ce558c6d9ed38b87a66fd751cef617574b375e" };
pub const BINARYEN: Source = Source { url: "https://github.com/WebAssembly/binaryen/releases/download/version_133/binaryen-version_133-x86_64-linux.tar.gz", sha256: "2dc9c7813f5375db93d96ead4b78222fcc3e2677bbb832297af4797782a37489" };

/// Waits until no other process holds this lock. It is free again when the result is dropped, or the process ends.
pub fn alone(lock: &Path) -> Res<fs::File> {
    if let Some(d) = lock.parent() { fs::create_dir_all(d)?; }
    let f = fs::File::create(lock)?; f.lock()?;
    Ok(f)
}
/// Makes one directory from a name, or returns what was made from the same inputs before: these builds take a minute.
pub fn kept(name: &str, inputs: &[&[u8]], make: impl FnOnce(&Path) -> Res) -> Res<PathBuf> {
    let key: String = inputs.iter().map(|i| pkg::hash(i)).collect();
    let out = root().join("target/unix").join(format!("{name}-{}", &pkg::hash(key.as_bytes())[..16]));
    if out.exists() { return Ok(out); }
    // Another run may be making the same one, perhaps from a copy of the project (tests/run.mjs).
    let _alone = alone(&root().join("target/unix").join(format!(".{name}.lock")))?;
    if out.exists() { return Ok(out); }
    println!("building {name}");
    let part = root().join("target/unix").join(format!("{name}-building"));
    fs::remove_dir_all(&part).ok(); fs::create_dir_all(&part)?;
    make(&part)?;
    fs::rename(&part, &out)?;
    Ok(out)
}
/// Every file below a directory, in a fixed order, as one input.
pub fn contents(dir: &Path) -> Res<Vec<u8>> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    let mut out = vec![];
    for e in entries { out.extend(e.file_name().as_encoded_bytes()); out.extend(if e.file_type()?.is_dir() { contents(&e.path())? } else { fs::read(e.path())? }); }
    Ok(out)
}
pub fn unpack(s: &Source, to: &Path) -> Res { run(Command::new("tar").arg("xf").arg(crate::packages::download(s.url, s.sha256)?).arg("-C").arg(to)) }
/// Configure fills in the files that end in `.in`.
fn keep_templates(dir: &Path) -> Res {
    for e in fs::read_dir(dir)? { let p = e?.path(); if p.is_dir() { keep_templates(&p)?; fs::remove_dir(&p).ok(); } else if p.extension().is_none_or(|e| e != "in") { fs::remove_file(p)?; } }
    Ok(())
}
pub fn patch(dir: &Path, level: &str, file: &Path) -> Res { run(Command::new("patch").args(["--quiet", level, "-d"]).arg(dir).arg("-i").arg(file)) }
/// Makes a finished program smaller. It also loses the zeros that it begins with anyway: there are megabytes of them in large ones.
pub fn optimize(program: &[u8]) -> Res<Vec<u8>> {
    let (from, to) = (root().join("target/system").join(format!("pack-{}", std::process::id())), root().join("target/system").join(format!("packed-{}", std::process::id())));
    fs::write(&from, program)?;
    let features = ["exception-handling", "bulk-memory", "bulk-memory-opt", "mutable-globals", "sign-ext", "nontrapping-float-to-int", "multivalue", "reference-types", "gc"].map(|f| format!("--enable-{f}"));
    run(Command::new(only_entry(&fetch(&BINARYEN)?)?.join("bin/wasm-opt")).args(features).arg("-O2").arg(&from).arg("-o").arg(&to))?;
    let packed = fs::read(&to)?;
    fs::remove_file(from)?; fs::remove_file(to)?;
    Ok(packed)
}
/// Lets a program that imports `ure_v0.fork` save its call stack and come back to it.
pub fn forkable(program: &Path, out: &Path, more: &[&str]) -> Res {
    // Before Binaryen takes the place of thread-local variables for a constant and writes it into the code.
    let mut wasm = fs::read(program)?;
    usi::module::own_variables(&mut wasm);
    let ready = out.with_extension("before-asyncify");
    fs::write(&ready, wasm)?;
    let features = ["exception-handling", "bulk-memory", "bulk-memory-opt", "mutable-globals", "sign-ext", "nontrapping-float-to-int", "multivalue", "reference-types"].map(|f| format!("--enable-{f}"));
    run(Command::new(only_entry(&fetch(&BINARYEN)?)?.join("bin/wasm-opt")).args(features).args(more).args(["-O2", if ["KEEP_NAMES", "STRICT_IN"].iter().any(|v| std::env::var_os(v).is_some()) { "-g" } else { "--strip-debug" }, "--asyncify", "--pass-arg=asyncify-imports@ure_v0.fork"]).arg(&ready).arg("-o").arg(out))?;
    Ok(fs::remove_file(&ready)?)
}

fn bash_files() -> Res<PathBuf> {
    let ours = root().join("sdk/bash");
    let patches = (1..).zip(BASH_PATCHES).map(|(n, sha256)| crate::packages::download(&format!("https://ftp.gnu.org/gnu/bash/bash-5.3-patches/bash53-{n:03}"), sha256)).collect::<Res<Vec<_>>>()?;
    let cc = cc()?;
    kept("bash", &[BASH.sha256.as_bytes(), BASH_PATCHES.concat().as_bytes(), &contents(&ours)?, &cc.1, include_bytes!("unix.rs")], |dir| {
        let (source, build) = (dir.join("bash-5.3"), dir.join("build"));
        unpack(&BASH, dir)?;
        for p in &patches { patch(&source, "-p0", p)?; }
        // For tests/bash/run.mjs. The official patches change some of the tests.
        for d in ["tests", "support"] { run(Command::new("cp").arg("-r").arg(source.join(d)).arg(dir.join(d)))?; }
        // The source goes into the HTML file, so it only keeps what building needs.
        for d in ["tests", "autom4te.cache"] { fs::remove_dir_all(source.join(d)).ok(); }
        for d in ["doc", "lib/readline/doc", "examples", "po"] { keep_templates(&source.join(d))?; }
        run(Command::new("tar").args(["--sort=name", "--mtime=@0", "--owner=0", "--group=0", "--numeric-owner", "-cf"]).arg(dir.join("bash-5.3.20.tar")).arg("-C").arg(dir).arg("bash-5.3"))?;
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        fs::create_dir_all(&build)?;
        let quiet = |c: &mut Command| -> Res { let o = c.current_dir(&build).env("CC", &cc.0).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").env("CC_FOR_BUILD", "gcc -std=gnu17").output()?; if o.status.success() { Ok(()) } else { Err(format!("{c:?}:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).into()) } };
        quiet(Command::new(source.join("configure")).args(["--build=x86_64-pc-linux-gnu", "--host=wasm32-unknown-wasi", "--without-bash-malloc", "--disable-nls", "--disable-net-redirections"]))?;
        quiet(Command::new("sh").arg(ours.join("config.sh")).arg("config.h"))?;
        quiet(Command::new("make").args([&format!("-j{}", std::thread::available_parallelism()?), "CC_FOR_BUILD=gcc -std=gnu17", "CFLAGS=-w -std=gnu23 -DNEED_EXTERN_PC", "bash"]))?;
        forkable(&build.join("bash"), &dir.join("bash.wasm"), &[])?;
        fs::copy(source.join("COPYING"), dir.join("COPYING"))?;
        fs::remove_dir_all(&source)?; Ok(fs::remove_dir_all(&build)?)
    })
}
/// GNU Bash. Its licence asks for the source next to the program, so the package contains all that is needed to build it.
pub fn bash() -> Res<(Manifest, Files)> {
    let (dir, ours) = (bash_files()?, root().join("sdk/bash"));
    let f = vec![
        ("/usr/bin/bash".into(), fs::read(dir.join("bash.wasm"))?),
        ("/usr/bin/sh".into(), applet("/usr/bin/bash")),
        ("/usr/share/misc/config.guess".into(), fs::read(ours.join("config.guess"))?),
        ("/usr/share/licenses/bash/COPYING".into(), fs::read(dir.join("COPYING"))?),
        ("/usr/share/licenses/bash/wasi-libc.txt".into(), fs::read(root().join("crates/xtask/licenses/wasi-libc.txt"))?),
        ("/usr/src/bash/bash-5.3.20.tar".into(), fs::read(dir.join("bash-5.3.20.tar"))?),
        ("/usr/src/bash/ure.patch".into(), fs::read(ours.join("ure.patch"))?),
        ("/usr/src/bash/config.sh".into(), fs::read(ours.join("config.sh"))?),
        ("/usr/src/bash/build.sh".into(), fs::read(ours.join("build.sh"))?),
    ];
    Ok((Manifest {
        name: "bash".into(), version: "5.3.20".into(), title: "GNU Bash".into(),
        description: "The shell that most scripts are written for, and the one in the terminal. Includes its source code in /usr/src/bash, as its licence asks.".into(),
        license: "GPL-3.0-or-later".into(), homepage: "https://www.gnu.org/software/bash/".into(), ..Manifest::default()
    }, f))
}

fn toybox_files() -> Res<PathBuf> {
    let ours = root().join("sdk/toybox");
    let cc = cc()?;
    kept("toybox", &[TOYBOX.sha256.as_bytes(), &contents(&ours)?, &cc.1, include_bytes!("unix.rs")], |dir| {
        unpack(&TOYBOX, dir)?;
        let source = only_entry(dir)?;
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        let quiet = |c: &mut Command| -> Res { let o = c.current_dir(&source).env("CC", &cc.0).env("HOSTCC", "gcc").env("NOBUILD", "1").output()?; if o.status.success() { Ok(()) } else { Err(format!("{c:?}:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).into()) } };
        quiet(Command::new("make").arg(format!("KCONFIG_ALLCONFIG={}", ours.join("config").display())).arg("allnoconfig"))?;
        // Makes the headers that depend on the chosen commands, and a list of their files. Its own compiling needs a Unix.
        quiet(Command::new("bash").arg("scripts/make.sh"))?;
        let commands: Vec<String> = fs::read_to_string(source.join(".config"))?.lines().filter_map(|l| Some(l.strip_prefix("CONFIG_")?.strip_suffix("=y")?.to_lowercase())).filter(|c| !c.starts_with("toybox")).collect();
        let list = fs::read_to_string(source.join("generated/build.sh"))?;
        let mut files: Vec<PathBuf> = list.split([' ', '\n', '"']).filter(|w| w.starts_with("toys/") && w.ends_with(".c")).map(|w| source.join(w)).collect();
        files.sort(); files.dedup();
        for e in fs::read_dir(source.join("lib"))? { let p = e?.path(); if p.extension().is_some_and(|e| e == "c") && p.file_name().is_some_and(|n| n != "net.c") { files.push(p); } }
        files.extend([source.join("main.c"), ours.join("compat/ure-net.c")]);
        files.sort();
        let objects: Vec<PathBuf> = (0..files.len()).map(|n| dir.join(format!("{n}.o"))).collect();
        for (c, o) in files.iter().zip(&objects) {
            run(Command::new(&cc.0).current_dir(&source).args(["-w", "-funsigned-char", "-std=gnu17", "-I", ".", "-ffunction-sections", "-fdata-sections", "-fno-strict-aliasing", "-DTOYBOX_VERSION=\"0.8.15\"", "-include", "ure-compat.h", "-D_WASI_EMULATED_MMAN", "-isystem"]).arg(ours.join("compat")).arg("-c").arg(c).arg("-o").arg(o))?;
        }
        let program = dir.join("toybox");
        run(Command::new(&cc.0).arg("-Wl,--gc-sections").args(&objects).arg("-Wl,-lwasi-emulated-mman").arg("-o").arg(&program))?;
        // Toybox calls functions with other arguments than they declare, which WebAssembly checks and a processor does not.
        forkable(&program, &dir.join("toybox.wasm"), &["--fpcast-emu"])?;
        fs::write(dir.join("commands"), commands.join("\n"))?;
        fs::copy(source.join("LICENSE"), dir.join("LICENSE"))?;
        for o in objects.iter().chain([&program]) { fs::remove_file(o)?; }
        Ok(fs::remove_dir_all(&source)?)
    })
}
pub fn toybox() -> Res<(Manifest, Files)> {
    let dir = toybox_files()?;
    let mut f: Files = vec![("/usr/lib/toybox.wasm".into(), fs::read(dir.join("toybox.wasm"))?)];
    for c in fs::read_to_string(dir.join("commands"))?.lines() { f.push((format!("/usr/bin/{c}"), applet("/usr/lib/toybox.wasm"))); }
    f.push(("/usr/share/licenses/toybox/LICENSE".into(), fs::read(dir.join("LICENSE"))?));
    f.push(("/usr/share/licenses/toybox/wasi-libc.txt".into(), fs::read(root().join("crates/xtask/licenses/wasi-libc.txt"))?));
    Ok((Manifest {
        name: "toybox".into(), version: "0.8.15".into(), title: "Text and file tools (Toybox)".into(),
        description: "The tools scripts use besides the basic ones: grep, sed, awk, find, xargs, tar, gzip, diff, patch, vi, less-like paging and others, as one small program.".into(),
        license: "0BSD".into(), homepage: "https://landley.net/toybox/".into(), ..Manifest::default()
    }, f))
}

/// A compiler for URE in one command, as configure scripts want it, and everything that decides what it makes.
fn cc() -> Res<(PathBuf, Vec<u8>)> {
    let sdk = Sdk::get()?;
    let ld = crate::packages::linker()?;
    let script = format!(r#"#!/bin/sh
for a; do case $a in -c|-E|-S|-M|-MM) compile=1;; esac; done
set -- --target=wasm32-wasip1 -O2 -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_GNU_SOURCE -nostdlibinc -isystem '{}' -isystem '{}' -mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh=true -mexception-handling "$@"
[ "$compile" ] && exec clang "$@"
exec clang -B '{ld}' --ld-path='{ld}/wasm-ld' -nostdlib -Wl,-z,stack-size=8388608 -Wl,--stack-first -Wl,--export=__stack_pointer '{lib}/crt1-command.o' '{}' "$@" -x none -L'{lib}' '{}' -lsetjmp -lc-printscan-long-double -lwasi-emulated-signal -lwasi-emulated-process-clocks -lc '{}'
"#, sdk.headers[0].display(), sdk.headers[1].display(), crate::image::start_object()?.display(), sdk.ours.display(), sdk.builtins.display(), ld = ld.display(), lib = sdk.libraries.display());
    let at = root().join("target/system/ure-cc");
    fs::write(&at, &script)?;
    fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
    let version = Command::new("clang").arg("--version").output()?.stdout;
    Ok((at, [script.into_bytes(), version, contents(&root().join("sdk/libc"))?, fs::read(root().join("tools/ure-start.c"))?].concat()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_one_at_a_time() {
        let lock = std::env::temp_dir().join(format!("ure-lock-{}", std::process::id())); let held = alone(&lock).unwrap();
        let (l, (tx, rx)) = (lock.clone(), std::sync::mpsc::channel()); let other = std::thread::spawn(move || { let _a = alone(&l).unwrap(); tx.send(()).unwrap(); });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err(), "it waits"); drop(held); rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap(); other.join().unwrap(); fs::remove_file(lock).ok();
    }
}
