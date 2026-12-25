//! `cargo xtask build` makes dist/ure.html and dist/ure-mt.html. `cargo xtask serve` serves dist/ with the isolation
//! headers that the multithreaded build needs. `cargo xtask packages rust` makes the experimental
//! package for Rust in dist/, and `cargo xtask packages python` the one for Python that the HTML files contain, and
//! `cargo xtask packages java` the optional one for Java, `cargo xtask packages maven` Maven, `cargo xtask packages jedit` jEdit, `cargo xtask packages bluej` BlueJ.
mod autotools;
mod cmake;
mod curl;
mod cxx;
mod browser;
mod host;
mod image;
mod java;
mod javafx;
mod bluej;
mod jedit;
mod kotlin;
mod lua;
mod maven;
mod musl;
mod node;
mod openssl;
mod packages;
mod perl;
mod pkgconf;
mod dotnet;
mod git;
mod gnu;
mod nano;
mod go;
mod icu;
mod php;
mod ruby;
mod python;
mod r;
mod stack;
mod tls;
mod terminfo; mod tmux; mod unix;
mod unzip;
mod x11;
mod serve;

use base64::{Engine, prelude::BASE64_STANDARD};
use std::{env, error::Error, fs, io::Write, path::{Path, PathBuf}, process::Command};

pub type Res<T = ()> = Result<T, Box<dyn Error>>;
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("crates/xtask is two levels down").into() }
/// Keeps this computer's directory names out of the result, which also makes builds reproducible elsewhere.
pub fn remap() -> String { format!("--remap-path-prefix={}=/cargo --remap-path-prefix={}=/ure", image::cargo_home().display(), root().display()) }
pub fn run(c: &mut Command) -> Res { let s = c.status()?; if s.success() { Ok(()) } else { Err(format!("{c:?} failed").into()) } }
pub fn cargo() -> Command { let mut c = Command::new(env::var("CARGO").unwrap_or("cargo".into())); c.current_dir(root()); c }

/// Programs that tests run unchanged.
const FIXTURES: &[(&str, packages::Source)] = &[
    ("drjava", packages::Source { url: "https://sourceforge.net/projects/drjava/files/1.%20DrJava%20Stable%20Releases/drjava-stable-20120818-r5686/drjava-stable-20120818-r5686.jar/download", sha256: "c0d6506b201bd8af1b327fbf9bccc4c7da73e61b30c382b2584f0653fe5d4fc0" }),
    // For tests/perl.
    ("perl", perl::PERL),
    ("ruby", ruby::RUBY),
    ("ffi", packages::Source { url: "https://rubygems.org/downloads/ffi-1.17.4.gem", sha256: "bcd1642e06f0d16fc9e09ac6d49c3a7298b9789bcb58127302f934e437d60acf" }),
    ("r", r::R),
    ("php", php::PHP),
    // Its licence allows no redistribution: only tests fetch it, from Auburn University's own site, and URE never ships it.
    ("jgrasp", packages::Source { url: "https://www.jgrasp.org/dl4g/jgrasp/jgrasp210_02.zip", sha256: "fc4235af609e50ad3c1539e6de4ae85a2c306df7542f84717687fd4a9208f72a" }),
];

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("build") => build(args.iter().any(|a| a == "--testing")),
        Some("packages") => packages::build(args.get(1).map(String::as_str)),
        Some("frames") if args.len() == 3 => fs::read(&args[1]).map_err(Into::into).and_then(|b| stack::show_frames(&b)).and_then(|b| Ok(fs::write(&args[2], b)?)),
        // For the compilers of the JavaFX build (javafx.rs): a library as URE's cc leaves it, whose calls through pointers forgive as native ones do.
        Some("finish-library") if args.len() == 2 => fs::read(&args[1]).map_err(Into::into).and_then(|b| casts::library(&b)).and_then(|mut b| { usi::module::own_variables(&mut b); Ok(fs::write(&args[1], b)?) }),
        // The same for programs for Linux (musl.rs).
        Some("finish-program") if args.len() == 2 => fs::read(&args[1]).map_err(Into::into).map(|mut b| { usi::module::own_variables(&mut b); b }).and_then(|b| if std::env::var_os("POINTERS_ON_STACK").is_some() { casts::spill(&b) } else { Ok(b) }).and_then(|b| casts::forkable(&b)).and_then(|b| if let Ok(loose) = std::env::var("LOOSE_IN") {
            // The other way round: the only functions whose calls are to be forgiving.
            casts::program_only(&b, &|n| loose.split(',').any(|l| n.starts_with(l))).and_then(|b| if std::env::var_os("KEEP_NAMES").is_some() { Ok(b) } else { casts::without_names(&b) })
        } else { match std::env::var("STRICT_IN") {
            // The beginnings of the names of functions that make sure themselves which functions they call.
            Ok(sure) => casts::program_but(&b, &|n| sure.split(',').any(|s| n.starts_with(s))).and_then(|b| if std::env::var_os("KEEP_NAMES").is_some() { Ok(b) } else { casts::without_names(&b) }),
            Err(_) => casts::program(&b),
        } }).and_then(|b| Ok(fs::write(&args[1], b)?)),
        // For the tests: a program, optimized as those in packages are.
        Some("optimize") if args.len() == 3 => fs::read(&args[1]).map_err(Into::into).and_then(|b| unix::optimize(&b)).and_then(|b| Ok(fs::write(&args[2], b)?)),
        Some("javafx-tree") if args.len() == 2 => javafx::work_tree(Path::new(&args[1])),
        Some("serve") => serve::serve(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(8787)),
        // A program that tests run as its makers publish it: its path, downloaded once.
        // Prints the path of a compiler for Linux programs, which tests/musl uses.
        Some("linux-openssl") => musl::compiler().and_then(|cc| { let of = std::fs::read(&cc)?; tls::openssl(&(cc, of)) }).map(|p| println!("{}", p.display())),
        Some("linux-cc") => unix::alone(&root().join("target/system/.linux-cc.lock")).and_then(|_alone| musl::compiler_cxx()).map(|p| println!("{}\n{}", p.with_file_name("linux-cc").display(), p.display())),
        // Compiles the Go program in a directory for URE.
        Some("linux-go") if args.len() == 3 => fs::canonicalize(&args[1]).map_err(Into::into).and_then(|from| go::program(&from, &std::path::absolute(&args[2])?)),
        Some("fixture") if args.len() == 2 && args[1] == "lua" => lua_tests().map(|p| println!("{}", p.display())),
        Some("fixture") if args.len() == 2 && args[1] == "tmux" => tmux::tmux().map(|p| println!("{}", p.display())),
        Some("fixture") if args.len() == 2 && args[1] == "fastfetch" => musl::fastfetch().map(|p| println!("{}", p.display())),
        Some("fixture") if args.len() == 2 => FIXTURES.iter().find(|(n, _)| *n == args[1]).ok_or_else(|| format!("no fixture {}", args[1]).into()).and_then(|(_, s)| packages::download(s.url, s.sha256)).map(|p| println!("{}", p.display())),
        _ => Err("usage: cargo xtask build [--testing] | packages rust|python|java|javafx|maven|jedit|bluej|node|x11|sdl|fltk|perl|ruby|php|go|dotnet|r|kotlin|curl|luarocks|cmake|autotools | fixture drjava|jgrasp|fastfetch|lua|perl|ruby|r|php | serve [port]".into()),
    };
    if let Err(e) = r { eprintln!("error: {e}"); std::process::exit(1); }
}

/// Lua's official tests, unpacked for tests/browser/lua.test.mjs. URE does not ship them.
fn lua_tests() -> Res<PathBuf> {
    const TESTS: packages::Source = packages::Source { url: "https://www.lua.org/tests/lua-5.5.1-tests.tar.gz", sha256: "da07b543872dc0bb2ff12aabd0c248578d78df3eb6b67efdc537a46d455c7f31" };
    let dir = root().join("target/fixtures");
    fs::create_dir_all(&dir)?;
    unix::unpack(&TESTS, &dir)?;
    Ok(dir.join("lua-5.5.1-tests"))
}

/// Testing builds export extra functions for the conformance suite, and go to target/testing instead of dist.
fn build(testing: bool) -> Res {
    let image = pack(&usi::encode(&image::build(VERSION)?))?;
    // The conformance suite does without them.
    let (id, packages) = if testing { Default::default() } else { packages::builtin()? };
    let packages = BASE64_STANDARD.encode(packages);
    let out = root().join(if testing { "target/testing" } else { "dist" });
    fs::create_dir_all(&out)?;
    for (name, threads) in [("ure.html", false), ("ure-mt.html", true)] {
        let mut features = vec![]; if threads { features.push("threads"); }
        let (runtime_js, runtime) = bindgen("runtime", &features)?;
        if testing { features.push("testing"); }
        let (web_js, web) = bindgen("web", &features)?;
        let assets = root().join("crates/web/assets");
        let mut page = fs::read_to_string(assets.join("page.html"))?;
        let process_js = runtime_js + &fs::read_to_string(root().join("crates/runtime/src/dl.js"))? + &fs::read_to_string(root().join("crates/runtime/src/ffi.js"))? + &fs::read_to_string(root().join("crates/runtime/src/embed.js"))? + &fs::read_to_string(root().join("crates/runtime/src/gl.js"))? + &fs::read_to_string(root().join("crates/runtime/src/gl-types.js"))? + &fs::read_to_string(root().join("crates/runtime/src/threads.js"))? + &fs::read_to_string(root().join("crates/runtime/src/prelude.js"))?;
        let mut loader = fs::read_to_string(assets.join("loader.js"))?;
        if testing { loader = loader.replace("wasm_bindgen.start_desktop(worker, image, packages)", "globalThis.ureTest = handle => wasm_bindgen.TestKit.start(worker, image, handle)"); }
        for (key, value) in [("style", fs::read_to_string(assets.join("style.css"))?), ("loader", loader), ("web-js", web_js), ("process-js", process_js), ("web-wasm", pack(&web)?), ("runtime-wasm", pack(&runtime)?), ("system-image", image.clone()), ("packages-id", id.clone()), ("packages", packages.clone())] {
            // The HTML parser would end the element here.
            if value.contains("</script") || value.contains("<!--") { return Err(format!("{key} cannot be embedded in HTML").into()); }
            page = page.replacen(&format!("{{{{{key}}}}}"), &value, 1);
        }
        fs::write(out.join(name), &page)?;
        println!("{} ({:.1} MB)", out.join(name).display(), page.len() as f64 / 1e6);
    }
    Ok(())
}
fn bindgen(krate: &str, features: &[&str]) -> Res<(String, Vec<u8>)> {
    run(cargo().env("RUSTFLAGS", remap()).args(["build", "--quiet", "--release", "--target", "wasm32-unknown-unknown", "-p", krate, "--features", &features.join(",")]))?;
    let mut b = wasm_bindgen_cli_support::Bindgen::new();
    let mut out = b.input_path(root().join(format!("target/wasm32-unknown-unknown/release/{krate}.wasm"))).no_modules(true)?.typescript(false).remove_name_section(true).remove_producers_section(true).generate_output().map_err(|e| format!("{e:#}"))?;
    // The glue works out its own script's address, which is never used: URE hands it the module's bytes. Inline in the page, that
    // address is empty, and a page opened from a blob: URL cannot resolve an empty address, so the glue would stop there.
    const WHERE: &str = "script_src = new URL(document.currentScript.src, location.href).toString();";
    let js = out.js().to_string();
    if !js.contains(WHERE) { return Err(format!("{krate}: wasm-bindgen's glue no longer has `{WHERE}`").into()); }
    Ok((js.replace(WHERE, "if (document.currentScript.src) { script_src = new URL(document.currentScript.src, location.href).toString(); }"), out.wasm_mut().emit_wasm()))
}
fn pack(b: &[u8]) -> Res<String> { let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::best()); z.write_all(b)?; Ok(BASE64_STANDARD.encode(z.finish()?)) }
