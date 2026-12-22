//! The system image: programs and licences that get installed into the user's folder under /system.
use crate::{Res, cargo, root, run};
use kernel::root::Image;
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, process::Command};

const COREUTILS: &str = "0.9.0";
/// The version in coreutils' lock file, which tools/filetime-wasm.rs completes for WASI.
const FILETIME: crate::packages::Source = crate::packages::Source { url: "https://static.crates.io/crates/filetime/filetime-0.2.29.crate", sha256: "5c287a33c7f0a620c38e641e7f60827713987b3c0f26e8ddc9462cc69cf75759" };
const APPLETS: &str = include_str!("../../../tools/coreutils-applets.txt");

/// Linked into every program URE builds, see tools/ure-start.c.
pub fn start_object() -> Res<PathBuf> {
    let out = root().join("target/system/ure-start.o");
    fs::create_dir_all(root().join("target/system"))?;
    run(Command::new("clang").args(["--target=wasm32-wasip1", "-O2", "-c"]).arg(root().join("tools/ure-start.c")).arg("-o").arg(&out))?;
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
    wasi(cargo().args(["build", "--quiet", "--release", "-p", krate]).env("CC_wasm32_wasip1", "clang").env("AR_wasm32_wasip1", "llvm-ar").env("CFLAGS_wasm32_wasip1", flags), "target/guest-c", "3", "-C link-arg=-zstack-size=8388608")?;
    Ok(fs::read(root().join(format!("target/guest-c/wasm32-wasip1/release/{krate}.wasm")))?)
}

pub fn build(version: &str) -> Res<Image> {
    let (modes, times) = (root().join("tools/no-modes.c"), root().join("tools/filetime-wasm.rs"));
    let dir = root().join("target/system").join(format!("coreutils-{}", &pkg::hash(&[fs::read(&modes)?, fs::read(&times)?].concat())[..12]));
    let coreutils = dir.join("bin/coreutils.wasm");
    if !coreutils.exists() {
        println!("building coreutils {COREUTILS}");
        fs::create_dir_all(&dir)?;
        let object = dir.join("no-modes.o");
        run(Command::new("clang").args(["--target=wasm32-wasip1", "-O2", "-c"]).arg(&modes).arg("-o").arg(&object))?;
        let wrap = format!("-C link-arg={} -C link-arg=--wrap=chmod -C link-arg=--wrap=fchmod -C link-arg=--wrap=fchmodat", object.display());
        crate::unix::unpack(&FILETIME, &dir)?;
        let filetime = dir.join("filetime-0.2.29");
        fs::copy(&times, filetime.join("src/wasm.rs"))?;
        let patch = format!("patch.crates-io.filetime.path={:?}", filetime.display().to_string());
        wasi(cargo().args(["install", "--force", "coreutils", "--version", COREUTILS, "--locked", "--no-default-features", "--features", "feat_wasm", "--config", &patch, "--root"]).arg(&dir), "target/coreutils-build", "s", &wrap)?;
    }
    let mut files = vec![
        ("/system/bin/sh".into(), guest("sh")?),
        ("/system/bin/pkg".into(), guest("pkg")?),
        ("/system/bin/ps".into(), b"#!ure-applet /system/bin/sh\n".to_vec()),
        ("/system/bin/confine".into(), b"#!ure-applet /system/bin/sh\n".to_vec()),
        ("/system/lib/coreutils.wasm".into(), fs::read(coreutils)?),
        ("/etc/passwd".into(), b"root:x:0:0:root:/:/bin/bash\nuser:x:1000:1000:user:/home/user:/bin/bash\n".to_vec()),
        ("/etc/bash.bashrc".into(), fs::read(root().join("sdk/bash/bash.bashrc"))?),
        ("/etc/termcap".into(), fs::read(root().join("sdk/bash/termcap"))?),
        ("/etc/os-release".into(), format!("NAME=URE\nID=ure\nPRETTY_NAME=\"URE {v}\"\nVERSION=\"{v}\"\nVERSION_ID={v}\n", v = env!("CARGO_PKG_VERSION")).into_bytes()),
        ("/etc/hosts".into(), b"127.0.0.1 localhost ure\n::1 localhost ip6-localhost\n".to_vec()),
        // Asked through the wisp server.
        ("/etc/resolv.conf".into(), b"nameserver 1.1.1.1\nnameserver 8.8.8.8\n".to_vec()),
        ("/etc/services".into(), fs::read(root().join("sdk/etc/services"))?),
        ("/etc/protocols".into(), fs::read(root().join("sdk/etc/protocols"))?),
        ("/etc/hostname".into(), b"ure\n".to_vec()),
        ("/etc/shells".into(), b"/bin/sh\n/bin/bash\n/usr/bin/bash\n".to_vec()),
        ("/etc/nsswitch.conf".into(), b"passwd: files\ngroup: files\nhosts: files dns\nservices: files\nprotocols: files\n".to_vec()),
        ("/etc/group".into(), b"root:x:0:\nuser:x:1000:user\n".to_vec()),
        ("/system/share/licenses/URE.txt".into(), format!("URE is licensed under either of the following, at your choice.\n\n{}\n{}\n{}", fs::read_to_string(root().join("LICENSE-MIT"))?, "=".repeat(78), fs::read_to_string(root().join("LICENSE-APACHE"))?).into_bytes()),
        ("/system/share/licenses/THIRD_PARTY.txt".into(), licences()?.into_bytes()),
    ];
    files.extend(crate::tls::authorities()?);
    files.push(("/system/share/licenses/ca-certificates.txt".into(), b"/etc/ssl/cert.pem and /etc/ssl/certs/ca-certificates.crt are Mozilla's list of certificate authorities, as extracted by curl's project (https://curl.se/docs/caextract.html).\nThey are under the Mozilla Public License 2.0: https://www.mozilla.org/MPL/2.0/\n".to_vec()));
    let shortcuts = root().join("crates/web/assets/applications");
    for e in fs::read_dir(&shortcuts)? { let e = e?; files.push((format!("/system/share/applications/{}", e.file_name().to_string_lossy()), fs::read(e.path())?)); }
    files.extend(APPLETS.lines().map(|a| (format!("/system/bin/{a}"), b"#!ure-applet /system/lib/coreutils.wasm\n".to_vec())));
    Ok(Image { version: version.into(), files })
}

/// Licence texts of everything compiled into one of our crates.
pub fn licences_of(krate: &str) -> Res<String> {
    let mut all = BTreeMap::new();
    collect(&root().join("Cargo.toml"), &[], "wasm32-wasip1", &[krate], &mut all)?;
    let mut out = format!("{krate} includes the following software, and the Rust standard library (MIT OR Apache-2.0) and wasi-libc\n(Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT; parts derived from musl, MIT).\n");
    out += &listed(all);
    Ok(out)
}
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
