//! The system image: programs and licences that get installed into the user's folder under /system.
use crate::{Res, cargo, root, run};
use kernel::root::Image;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const COREUTILS: &str = "0.9.0";
const APPLETS: &str = include_str!("../../../tools/coreutils-applets.txt");

pub fn build(version: &str) -> Res<Image> {
    let dir = root().join("target/system");
    fs::create_dir_all(&dir)?;
    let enter = dir.join("enter-cwd.o");
    run(Command::new("clang").args(["--target=wasm32-wasip1", "-O2", "-c"]).arg(root().join("tools/enter-cwd.c")).arg("-o").arg(&enter))?;
    let flags = format!("-C link-arg={} {}", enter.display(), crate::remap());
    let wasi = |c: &mut Command, target: &str| { c.env("RUSTFLAGS", &flags).env("CARGO_PROFILE_RELEASE_STRIP", "true").env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s").args(["--target", "wasm32-wasip1", "--target-dir"]).arg(root().join(target)); };

    let coreutils = dir.join("bin/coreutils.wasm");
    if !coreutils.exists() {
        println!("building coreutils {COREUTILS} (first time only)");
        let mut c = cargo();
        c.args(["install", "coreutils", "--version", COREUTILS, "--locked", "--no-default-features", "--features", "feat_wasm", "--root"]).arg(&dir);
        wasi(&mut c, "target/coreutils-build");
        run(&mut c)?;
    }
    let mut c = cargo();
    c.args(["build", "--quiet", "--release", "-p", "sh"]);
    wasi(&mut c, "target/guest");
    run(&mut c)?;

    let mut files = vec![
        ("/system/bin/sh".into(), fs::read(root().join("target/guest/wasm32-wasip1/release/sh.wasm"))?),
        ("/system/lib/coreutils.wasm".into(), fs::read(coreutils)?),
        ("/system/share/licenses/URE.txt".into(), format!("URE is licensed under either of the following, at your choice.\n\n{}\n{}\n{}", fs::read_to_string(root().join("LICENSE-MIT"))?, "=".repeat(78), fs::read_to_string(root().join("LICENSE-APACHE"))?).into_bytes()),
        ("/system/share/licenses/THIRD_PARTY.txt".into(), licences()?.into_bytes()),
    ];
    files.extend(APPLETS.lines().map(|a| (format!("/system/bin/{a}"), b"#!ure-applet /system/lib/coreutils.wasm\n".to_vec())));
    Ok(Image { version: version.into(), files })
}

/// Licence texts of everything compiled into URE and its programs.
fn licences() -> Res<String> {
    let mut all = BTreeMap::new();
    let src = fs::read_dir(cargo_home().join("registry/src"))?.filter_map(|d| Some(d.ok()?.path().join(format!("coreutils-{COREUTILS}/Cargo.toml")))).find(|p| p.exists()).ok_or("coreutils source not found")?;
    collect(&root().join("Cargo.toml"), &["--features", "web/threads,runtime/threads"], "wasm32-unknown-unknown", &["web", "runtime"], &mut all)?;
    collect(&root().join("Cargo.toml"), &[], "wasm32-wasip1", &["sh"], &mut all)?;
    collect(&src, &["--no-default-features", "--features", "feat_wasm"], "wasm32-wasip1", &["coreutils"], &mut all)?;
    let mut out = String::from("URE includes the following software.\n\nThe Rust standard library (MIT OR Apache-2.0), and wasi-libc (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT;\nparts derived from musl, MIT) are linked into its programs. See https://github.com/rust-lang/rust and\nhttps://github.com/WebAssembly/wasi-libc for their notices.\n");
    for ((name, version), (licence, texts)) in all { out += &format!("\n{}\n{name} {version} — {licence}\n{}", "=".repeat(78), if texts.is_empty() { "(the package contains no licence file)\n".into() } else { texts }); }
    Ok(out)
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
