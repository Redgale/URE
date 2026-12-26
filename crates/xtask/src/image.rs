//! The system image: programs and licences that get installed into the user's folder under /system.
use crate::{Res, cargo, root, run};
use kernel::root::Image;
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, process::Command};

const COREUTILS: &str = "0.9.0";
/// The version in coreutils' lock file, which tools/filetime-wasm.rs completes for WASI.
const FILETIME: crate::packages::Source = crate::packages::Source { url: "https://static.crates.io/crates/filetime/filetime-0.2.29.crate", sha256: "5c287a33c7f0a620c38e641e7f60827713987b3c0f26e8ddc9462cc69cf75759" };
/// Its parts that `tools/coreutils.patch` changes: on WASI they guess where URE knows, as whether two names mean the same file, and refuse symbolic links.
const SOURCE: crate::packages::Source = crate::packages::Source { url: "https://static.crates.io/crates/coreutils/coreutils-0.9.0.crate", sha256: "b92df9b821533650f3797aadae46e547f72db281c1f8a27f381f36d54284d34b" };
const PARTS: [(&str, crate::packages::Source); 10] = [("uu_dd", crate::packages::Source { url: "https://static.crates.io/crates/uu_dd/uu_dd-0.9.0.crate", sha256: "a19b526a0e7b919499008f0c754e086051faff397a80e9fc534218b4448697c4" }),
    ("uu_touch", crate::packages::Source { url: "https://static.crates.io/crates/uu_touch/uu_touch-0.9.0.crate", sha256: "6b3a21ec9d6a78317f046aab8b5a40fec9efe98832f2a4c2b67d44f2dd82c774" }),
    ("uu_ls", crate::packages::Source { url: "https://static.crates.io/crates/uu_ls/uu_ls-0.9.0.crate", sha256: "69c715c1f9e3860a0529da09c1cb3f447b039b484645a0871258d5adeff91a4a" }),
    ("uu_mkdir", crate::packages::Source { url: "https://static.crates.io/crates/uu_mkdir/uu_mkdir-0.9.0.crate", sha256: "038c393054ee3931c7e241dedd6f60a7c82a32de2db8d3414a6691b1ed13a64b" }),
    ("uu_cat", crate::packages::Source { url: "https://static.crates.io/crates/uu_cat/uu_cat-0.9.0.crate", sha256: "fa0d90201534fe51276c19d3afe220fd45535358635b8a05d0eba0e4fe18f1f9" }),
    ("uu_tty", crate::packages::Source { url: "https://static.crates.io/crates/uu_tty/uu_tty-0.9.0.crate", sha256: "bc23baaf9a00eb9b59e0967af267c80f915bf1c486ef305a54edbec308c2aabc" }),
    ("uu_cp", crate::packages::Source { url: "https://static.crates.io/crates/uu_cp/uu_cp-0.9.0.crate", sha256: "c0a69a45bfd715ab216312745890e1cca464bdd8d218d86c1e901058b44c1439" }),
    ("uu_nproc", crate::packages::Source { url: "https://static.crates.io/crates/uu_nproc/uu_nproc-0.9.0.crate", sha256: "8364024e13856211cf80eb45ba0b939efeeb473821f48c0ed610a5ef5388cae5" }),
    ("platform-info", crate::packages::Source { url: "https://static.crates.io/crates/platform-info/platform-info-2.1.0.crate", sha256: "9368d62437c8cbb7c31ee37fd8c08a7d390e09a3ff75698a674953f46705ffcb" }),
    ("uucore", crate::packages::Source { url: "https://static.crates.io/crates/uucore/uucore-0.9.0.crate", sha256: "069b34217c27f611e1589f540f58118dbf226a9e407d38ab472052ff075a1dc2" })];
const APPLETS: &str = include_str!("../../../tools/coreutils-applets.txt");

/// Linked into every program URE builds, see tools/ure-start.c.
pub fn start_object() -> Res<PathBuf> {
    let source = root().join("tools/ure-start.c");
    // By another name when it changes: Cargo does not see that a file to link has other contents.
    let out = root().join(format!("target/system/ure-start-{}.o", &pkg::hash(&fs::read(&source)?)[..12]));
    if out.exists() { return Ok(out); }
    fs::create_dir_all(root().join("target/system"))?;
    run(Command::new("clang").args(["--target=wasm32-wasip1", "-O2", "-c"]).arg(source).arg("-o").arg(&out))?;
    Ok(out)
}
fn wasi(c: &mut Command, dir: &str, level: &str, more: &str) -> Res {
    let flags = format!("-C link-arg={} {} {more}", start_object()?.display(), crate::remap());
    run(c.env("RUSTFLAGS", flags).env("CARGO_PROFILE_RELEASE_STRIP", "true").env("CARGO_PROFILE_RELEASE_OPT_LEVEL", level).args(["--target", "wasm32-wasip1", "--target-dir"]).arg(root().join(dir)))
}
/// Builds one of our own crates as a URE program.
pub fn guest(krate: &str) -> Res<Vec<u8>> {
    wasi(cargo().args(["build", "--quiet", "--release", "-p", krate]), "target/guest", "s", "")?;
    Ok(fs::read(root().join(format!("target/guest/wasm32-wasip1/release/{krate}.wasm")))?)
}

/// Builds a program that contains C code. It gets speed and the 8 MB stack that C programs have.
pub fn guest_with_c(krate: &str, flags: &str) -> Res<Vec<u8>> {
    let zones = root().join(format!("target/system/zones-{}.o", &pkg::hash(&fs::read(root().join("sdk/libc/tz.c"))?)[..12]));
    run(Command::new("clang").args(["-O2", "-D_GNU_SOURCE", "-DWRAPPED", "-c"]).args(flags.split(' ')).arg(root().join("sdk/libc/tz.c")).arg("-o").arg(&zones))?;
    wasi(cargo().args(["build", "--quiet", "--release", "-p", krate]).env("CC_wasm32_wasip1", "clang").env("AR_wasm32_wasip1", "llvm-ar").env("CFLAGS_wasm32_wasip1", flags), "target/guest-c", "3", &format!("-C link-arg=-zstack-size=8388608 -C link-arg={} -C link-arg=--wrap=__secs_to_zone -C link-arg=--wrap=__tm_to_tzname", zones.display()))?;
    Ok(fs::read(root().join(format!("target/guest-c/wasm32-wasip1/release/{krate}.wasm")))?)
}

pub fn build(version: &str) -> Res<Image> {
    let (modes, times, changes) = (root().join("tools/modes.c"), root().join("tools/filetime-wasm.rs"), root().join("tools/coreutils.patch"));
    let dir = root().join("target/system").join(format!("coreutils-{}", &pkg::hash(&[fs::read(&modes)?, fs::read(&times)?, fs::read(&changes)?, fs::read(root().join("tools/ure-start.c"))?, b"with texts".to_vec()].concat())[..12]));
    let coreutils = dir.join("bin/coreutils.wasm");
    if !coreutils.exists() {
        println!("building coreutils {COREUTILS}");
        fs::create_dir_all(&dir)?;
        let object = dir.join("modes.o");
        run(Command::new("clang").args(["--target=wasm32-wasip1", "-O2", "-c"]).arg(&modes).arg("-o").arg(&object))?;
        let wrap = format!("-C link-arg={} {}", object.display(), ["chmod", "fchmod", "fchmodat", "stat", "lstat", "fstat", "fstatat", "getenv"].map(|f| format!("-C link-arg=--wrap={f}")).join(" "));
        crate::unix::unpack(&FILETIME, &dir)?;
        let filetime = dir.join("filetime-0.2.29");
        fs::copy(&times, filetime.join("src/wasm.rs"))?;
        let lib = filetime.join("src/lib.rs");
        let (text, theirs) = (fs::read_to_string(&lib)?, "    imp::open(p.as_ref())?.set_times(\n        fs::FileTimes::new()\n            .set_accessed(");
        if !text.contains(theirs) { return Err("filetime sets times in another way than expected".into()); }
        fs::write(&lib, text.replace(theirs, &format!("    #[cfg(target_os = \"wasi\")]\n    return imp::set_file_times(p.as_ref(), atime, mtime);\n    #[cfg(not(target_os = \"wasi\"))]\n{theirs}")))?;
        for (_, source) in &PARTS { crate::unix::unpack(source, &dir)?; }
        crate::unix::patch(&dir, "-p1", &changes)?;
        // uucore takes the texts of all commands into itself, from the folders beside its own.
        crate::unix::unpack(&SOURCE, &dir)?;
        let manifest = dir.join(format!("coreutils-{COREUTILS}/Cargo.toml"));
        let own = fs::read_to_string(&manifest)?;
        if !own.contains("[workspace]") { fs::write(&manifest, own + "\n[workspace]\n")?; }
        run(cargo().args(["fetch", "--quiet", "--locked", "--target", "wasm32-wasip1", "--manifest-path"]).arg(&manifest))?;
        let mut texts = 0;
        for registry in fs::read_dir(cargo_home().join("registry/src"))? {
            for e in fs::read_dir(registry?.path())? {
                let e = e?;
                let (name, english) = (e.file_name().to_string_lossy().into_owned(), e.path().join("locales/en-US.ftl"));
                if !name.starts_with("uu_") || !name.ends_with(&format!("-{COREUTILS}")) || !english.exists() { continue; }
                fs::create_dir_all(dir.join(&name).join("locales"))?;
                fs::copy(&english, dir.join(&name).join("locales/en-US.ftl"))?;
                texts += 1;
            }
        }
        if texts < 50 { return Err(format!("only {texts} commands of coreutils have texts").into()); }
        let ours: Vec<String> = PARTS.iter().flat_map(|(name, _)| ["--config".into(), format!("patch.crates-io.{name}.path={:?}", dir.join(format!("{name}-{}", if *name == "platform-info" { "2.1.0" } else { COREUTILS })).display().to_string())]).collect();
        let patch = format!("patch.crates-io.filetime.path={:?}", filetime.display().to_string());
        wasi(cargo().args(["install", "--force", "coreutils", "--version", COREUTILS, "--locked", "--no-default-features", "--features", "feat_wasm", "--config", &patch]).args(&ours).args(["--root"]).arg(&dir), "target/coreutils-build", "s", &wrap)?;
    }
    let mut files = vec![
        ("/system/bin/sh".into(), guest("sh")?),
        ("/system/bin/pkg".into(), guest("pkg")?),
        // Programs open a terminal by one of these names.
        ("/system/bin/xterm".into(), guest("xterm")?),
        ("/system/bin/x-terminal-emulator".into(), b"#!ure-applet /system/bin/xterm\n".to_vec()),
        ("/system/bin/confine".into(), b"#!ure-applet /system/bin/sh\n".to_vec()),
        ("/system/lib/coreutils.wasm".into(), fs::read(coreutils)?),
        ("/etc/passwd".into(), b"root:x:0:0:root:/:/bin/bash\nuser:x:1000:1000:user:/home/user:/bin/bash\nnobody:x:65534:65534:nobody:/:/usr/bin/nologin\n".to_vec()),
        ("/etc/bash.bashrc".into(), fs::read(root().join("sdk/bash/bash.bashrc"))?),
        ("/etc/termcap".into(), fs::read(root().join("sdk/bash/termcap"))?),
        ("/etc/os-release".into(), format!("NAME=URE\nID=ure\nPRETTY_NAME=\"URE {v}\"\nVERSION=\"{v}\"\nVERSION_ID={v}\n", v = env!("CARGO_PKG_VERSION")).into_bytes()),
        ("/etc/hosts".into(), b"127.0.0.1 localhost ure\n::1 localhost ip6-localhost\n".to_vec()),
        // Asked through the wisp server.
        ("/etc/resolv.conf".into(), b"nameserver 1.1.1.1\nnameserver 8.8.8.8\n".to_vec()),
        ("/etc/services".into(), fs::read(root().join("sdk/etc/services"))?),
        ("/etc/protocols".into(), fs::read(root().join("sdk/etc/protocols"))?),
        ("/etc/config.site".into(), fs::read(root().join("sdk/etc/config.site"))?),
        ("/etc/hostname".into(), b"ure\n".to_vec()),
        ("/etc/shells".into(), b"/bin/sh\n/bin/bash\n/usr/bin/bash\n".to_vec()),
        ("/etc/nsswitch.conf".into(), b"passwd: files\ngroup: files\nhosts: files dns\nservices: files\nprotocols: files\n".to_vec()),
        ("/etc/group".into(), b"root:x:0:\nuser:x:1000:user\nnobody:x:65534:\n".to_vec()),
        ("/system/share/licenses/URE.txt".into(), format!("URE is licensed under either of the following, at your choice.\n\n{}\n{}\n{}", fs::read_to_string(root().join("LICENSE-MIT"))?, "=".repeat(78), fs::read_to_string(root().join("LICENSE-APACHE"))?).into_bytes()),
        ("/system/share/licenses/THIRD_PARTY.txt".into(), licences()?.into_bytes()),
    ];
    files.extend(crate::tls::authorities()?);
    files.push(("/system/share/licenses/ca-certificates.txt".into(), b"/etc/ssl/cert.pem and /etc/ssl/certs/ca-certificates.crt are Mozilla's list of certificate authorities, as extracted by curl's project (https://curl.se/docs/caextract.html).\nThey are under the Mozilla Public License 2.0: https://www.mozilla.org/MPL/2.0/\n".to_vec()));
    let shortcuts = root().join("crates/web/assets/applications");
    for e in fs::read_dir(&shortcuts)? { let e = e?; files.push((format!("/system/share/applications/{}", e.file_name().to_string_lossy()), fs::read(e.path())?)); }
    files.extend(APPLETS.lines().map(|a| (format!("/system/bin/{a}"), b"#!ure-applet /system/lib/coreutils.wasm\n".to_vec())));
    let mut image = Image { id: String::new(), version: version.into(), files };
    image.id = pkg::hash(&usi::encode(&image));
    Ok(image)
}

/// Licence texts of everything compiled into one of our crates.
pub fn licences_of(krate: &str) -> Res<String> {
    let mut all = BTreeMap::new();
    collect(&root().join("Cargo.toml"), &[], "wasm32-wasip1", &[krate], &mut all)?;
    let mut out = format!("{krate} includes the following software, and the Rust standard library (MIT OR Apache-2.0) and wasi-libc\n(Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT; parts derived from musl, MIT).\n");
    out += &listed(all);
    Ok(out)
}
/// Of a program with a workspace of its own.
pub fn licences_in(manifest: &Path, target: &str, krate: &str) -> Res<String> { let mut all = BTreeMap::new(); collect(manifest, &[], target, &[krate], &mut all)?; Ok(format!("{krate} includes the following software, and the Rust standard library (MIT OR Apache-2.0).\n{}", listed(all))) }
/// Licence texts of everything compiled into URE and its programs.
fn licences() -> Res<String> {
    let mut all = BTreeMap::new();
    let src = fs::read_dir(cargo_home().join("registry/src"))?.filter_map(|d| Some(d.ok()?.path().join(format!("coreutils-{COREUTILS}/Cargo.toml")))).find(|p| p.exists()).ok_or("coreutils source not found")?;
    collect(&root().join("Cargo.toml"), &["--features", "web/threads,runtime/threads"], "wasm32-unknown-unknown", &["web", "runtime"], &mut all)?;
    collect(&root().join("Cargo.toml"), &[], "wasm32-wasip1", &["sh", "pkg"], &mut all)?;
    collect(&src, &["--no-default-features", "--features", "feat_wasm"], "wasm32-wasip1", &["coreutils"], &mut all)?;
    let mut out = String::from("URE includes the following software.\n\nThe Rust standard library (MIT OR Apache-2.0), and wasi-libc (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT;\nparts derived from musl, MIT) are linked into its programs. See https://github.com/rust-lang/rust and\nhttps://github.com/WebAssembly/wasi-libc for their notices.\n");
    out += &listed(all);
    Ok(out)
}
fn listed(all: Licences) -> String {
    let mut out = String::new();
    for ((name, version), (licence, texts)) in all { out += &format!("\n{}\n{name} {version} — {licence}\n{}", "=".repeat(78), if texts.is_empty() { "(the package contains no licence file)\n".into() } else { texts }); }
    out
}
pub fn cargo_home() -> std::path::PathBuf { std::env::var_os("CARGO_HOME").map(Into::into).unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".cargo")) }

type Licences = BTreeMap<(String, String), (String, String)>;
fn collect(manifest: &Path, features: &[&str], target: &str, roots: &[&str], all: &mut Licences) -> Res {
    let out = cargo().args(["metadata", "--format-version", "1", "--filter-platform", target, "--manifest-path"]).arg(manifest).args(features).output()?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).into_owned().into()); }
    let m: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let packages: BTreeMap<&str, &serde_json::Value> = m["packages"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or_default(), p)).collect();
    let nodes: BTreeMap<&str, &serde_json::Value> = m["resolve"]["nodes"].as_array().into_iter().flatten().map(|n| (n["id"].as_str().unwrap_or_default(), n)).collect();
    let mut todo: Vec<&str> = packages.iter().filter(|(_, p)| roots.contains(&p["name"].as_str().unwrap_or_default())).map(|(id, _)| *id).collect();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) { continue; }
        // Build-time and test-time dependencies are not shipped.
        todo.extend(nodes[id]["deps"].as_array().into_iter().flatten().filter(|d| d["dep_kinds"].as_array().into_iter().flatten().any(|k| k["kind"].is_null())).filter_map(|d| d["pkg"].as_str()));
        let p = packages[id];
        if p["source"].is_null() && p["name"] != "coreutils" { continue; }
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or_default()).parent().unwrap_or(Path::new("/"));
        let mut names: Vec<_> = fs::read_dir(dir)?.filter_map(|f| Some(f.ok()?.path())).filter(|f| f.is_file() && f.file_name().is_some_and(|n| { let n = n.to_string_lossy().to_uppercase(); n.starts_with("LICEN") || n.starts_with("COPYING") || n.starts_with("NOTICE") })).collect();
        names.sort();
        let texts = names.iter().map(|f| format!("\n--- {}\n{}\n", f.file_name().unwrap_or_default().to_string_lossy(), String::from_utf8_lossy(&fs::read(f).unwrap_or_default()).trim())).collect();
        all.insert((p["name"].as_str().unwrap_or_default().into(), p["version"].as_str().unwrap_or_default().into()), (p["license"].as_str().unwrap_or("see file").into(), texts));
    }
    Ok(())
}
