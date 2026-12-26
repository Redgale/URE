//! What loads pages in URE's browser (ADR 0048): the page-loading half of WispX Browser, with Scramjet and the epoxy client, in one HTML file.
//! It is a separate program under the AGPL, so its source is in the package too. URE's own part, with everything one sees, is in crates/web.
use crate::{Res, cargo, packages::{Files, Source, only_entry}, python::quiet, remap, root, unix::{kept, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// The same file as in WispX Browser's vendor/. Its source: https://github.com/MercuryWorkshop/scramjet
const SCRAMJET: Source = Source { url: "https://registry.npmjs.org/@mercuryworkshop/scramjet/-/scramjet-2.1.0.tgz", sha256: "8cb184b33815a4c6d8e7435d461307898af746def7d6453dca76db65ad19bac2" };
/// Only builds: MIT.
const ESBUILD: Source = Source { url: "https://registry.npmjs.org/@esbuild/linux-x64/-/linux-x64-0.28.2.tgz", sha256: "9573bb2233aab0f9ea7647d5cca9726113cc1768de61d66b17267f4db84488f6" };

/// All files below a directory with their paths, in order.
fn tree(dir: &Path, at: &str, out: &mut Vec<(String, Vec<u8>)>) -> Res {
    let mut l: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    l.sort_by_key(|e| e.file_name());
    for e in l {
        let name = format!("{at}{}", e.file_name().to_str().ok_or("a name")?);
        if e.file_type()?.is_dir() { tree(&e.path(), &format!("{name}/"), out)?; } else { out.push((name, fs::read(e.path())?)); }
    }
    Ok(())
}
fn key(files: &[(String, Vec<u8>)]) -> Vec<u8> { files.iter().flat_map(|(n, b)| [n.as_bytes(), b"\0", pkg::hash(b).as_bytes()].concat()).collect() }
/// TLS and HTTP over a wisp server, as JavaScript and WebAssembly.
fn epoxy(ours: &Path) -> Res<PathBuf> {
    let mut source = vec![];
    tree(&ours.join("epoxy"), "", &mut source)?;
    kept("epoxy", &[&key(&source), include_bytes!("browser.rs")], |dir| {
        let target = root().join("target/epoxy");
        // It needs one feature that is not stable; this keeps it on the compiler that builds the rest.
        quiet(cargo().current_dir(ours.join("epoxy")).env("RUSTC_BOOTSTRAP", "1").env("CARGO_TARGET_DIR", &target).env("CFLAGS", "-O3").env("RUSTFLAGS", format!("--cfg getrandom_backend=\"wasm_js\" {}", remap()))
            .args(["build", "--locked", "--release", "--target", "wasm32-unknown-unknown", "-p", "epoxy-client"]), &ours.join("epoxy"))?;
        let mut b = wasm_bindgen_cli_support::Bindgen::new();
        // Into files, as some of its JavaScript is in files of its own.
        b.input_path(target.join("wasm32-unknown-unknown/release/epoxy_client.wasm")).out_name("epoxy").web(true)?.typescript(false).remove_name_section(true).remove_producers_section(true).generate(dir).map_err(|e| format!("{e:#}"))?;
        Ok(fs::rename(dir.join("epoxy_bg.wasm"), dir.join("epoxy.wasm"))?)
    })
}
pub fn browser() -> Res<(Manifest, Files)> {
    let ours = root().join("sdk/browser");
    let epoxy = epoxy(&ours)?;
    let mut source = vec![];
    tree(&ours, "", &mut source)?;
    let dir = kept("browser", &[&key(&source), SCRAMJET.sha256.as_bytes(), ESBUILD.sha256.as_bytes(), epoxy.as_os_str().as_encoded_bytes(), include_bytes!("browser.rs")], |dir| {
        for (s, name) in [(&SCRAMJET, "sj"), (&ESBUILD, "esbuild")] { fs::create_dir(dir.join(name))?; unpack(s, &dir.join(name))?; }
        let sj = only_entry(&dir.join("sj"))?.join("dist");
        fs::copy(sj.join("scramjet.js"), sj.join("scramjet.js.txt"))?;
        quiet(Command::new(only_entry(&dir.join("esbuild"))?.join("bin/esbuild")).arg(ours.join("engine/main.ts"))
            .args(["--bundle", "--minify", "--format=iife", "--target=chrome137,firefox147", "--loader:.wasm=binary", "--loader:.txt=text", "--log-override:empty-import-meta=silent"])
            .args([format!("--alias:@sj={}", sj.display()), format!("--alias:@epoxy={}", epoxy.display()), format!("--outfile={}", dir.join("engine.js").display())]), dir)?;
        let js = fs::read_to_string(dir.join("engine.js"))?;
        if js.contains("</script") { return Err("the engine cannot be embedded in HTML".into()); }
        // The parser would take these two for the start of a comment and of a script in it.
        let js = js.replace("<!--", "\\x3C!--").replace("<script", "\\x3Cscript");
        fs::write(dir.join("engine.html"), format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>Browser</title></head><body><script>{js}</script></body></html>"))?;
        for d in ["sj", "esbuild"] { fs::remove_dir_all(dir.join(d))?; }
        Ok(fs::remove_file(dir.join("engine.js"))?)
    })?;
    let mut f: Files = vec![
        ("/usr/share/browser/engine.html".into(), fs::read(dir.join("engine.html"))?),
        ("/usr/share/applications/browser.desktop".into(), b"[Desktop Entry]\nType=Application\nName=Browser\nComment=Visits pages of the web through your wisp server\nExec=ure-app:browser\nIcon=browser\nCategories=Network;WebBrowser;\nKeywords=internet;web;www;search;\n".to_vec()),
        ("/usr/share/licenses/browser/LICENSE".into(), fs::read(ours.join("LICENSE"))?),
        ("/usr/share/licenses/browser/THIRD_PARTY.txt".into(), crate::image::licences_in(&ours.join("epoxy/Cargo.toml"), "wasm32-unknown-unknown", "epoxy-client")?.into_bytes()),
        ("/usr/share/licenses/browser/scramjet.txt".into(), b"Scramjet 2.1.0, AGPL-3.0-only, is in engine.html as its authors publish it on npm (@mercuryworkshop/scramjet).\nIts source: https://github.com/MercuryWorkshop/scramjet/tree/2b2adc6e649446b55c37f8fc910556386ab50a81\n".to_vec()),
    ];
    f.extend(source.into_iter().map(|(n, b)| (format!("/usr/src/browser/{n}"), b)));
    Ok((Manifest {
        name: "browser".into(), version: "0.3.0".into(), title: "Browser".into(),
        description: "Visits pages of the web through your wisp server: WispX Browser's way to load pages, with Scramjet 2.1.0 and the epoxy client. Pages run in URE's own origin, as in WispX Browser, with only Scramjet's rewriting between them and your files. Includes its source code in /usr/src/browser, as its licence asks.".into(),
        license: "AGPL-3.0-only".into(), homepage: "https://github.com/MercuryWorkshop/scramjet".into(), ..Manifest::default()
    }, f))
}
