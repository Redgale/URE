//! Go for Linux on WebAssembly (ADR 0052): its compiler and its `go` command as programs of URE, with the standard library compiled.
use crate::{Res, packages::{Files, Source, add}, python::quiet, root, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// The SHA-256 that go.dev gives, as for the next.
pub const GO: Source = Source { url: "https://go.dev/dl/go1.27.5.src.tar.gz", sha256: "72b8bac669666b1a72706f0703babf8936f316183afd4cdc479adb2a59b34779" };
/// Go is written in Go: what compiles it here.
const HOST: Source = Source { url: "https://go.dev/dl/go1.27.5.linux-amd64.tar.gz", sha256: "174b28eaedab04ef98bf14ee72d24122d14f66fcde618c76028b61d9f88fff91" };
const TOOLS: [&str; 5] = ["asm", "compile", "cover", "link", "vet"];

fn go(at: &Path, args: &[&str], ours: bool) -> Command {
    let mut c = Command::new(at.join("go/bin/go"));
    c.args(args).envs([("GOTOOLCHAIN", "local"), ("GOPROXY", "off"), ("GOTELEMETRY", "off"), ("GOFLAGS", ""), ("GOENV", "off")]).env("GOCACHE", at.join("cache")).env("GOPATH", at.join("path")).env_remove("GOROOT");
    if ours { c.env("GOOS", "linux").env("GOARCH", "wasm"); }
    c
}
/// Go with sdk/go/ure.patch, for this computer: it compiles programs for URE.
pub fn cross() -> Res<PathBuf> {
    let ours = root().join("sdk/go");
    kept("go-cross", &[GO.sha256.as_bytes(), HOST.sha256.as_bytes(), &contents(&ours)?, include_bytes!("go.rs")], |dir| {
        let host = dir.join("host");
        fs::create_dir(&host)?;
        unpack(&HOST, &host)?;
        unpack(&GO, dir)?;
        let at = dir.join("go");
        patch(&at, "-p1", &ours.join("ure.patch"))?;
        quiet(Command::new("bash").arg("make.bash").envs([("GOTOOLCHAIN", "local"), ("GOPROXY", "off"), ("GOTELEMETRY", "off"), ("GOENV", "off")]).env("GOROOT_BOOTSTRAP", host.join("go")).env("GOCACHE", dir.join("cache")).env("GOPATH", dir.join("path")).env_remove("GOROOT").env_remove("GOFLAGS"), &at.join("src"))?;
        quiet(go(dir, &["install", "-trimpath", "std"], true).env("GODEBUG", "installgoroot=all"), dir)?;
        let out = dir.join("wasm");
        fs::create_dir(&out)?;
        let tools: Vec<String> = TOOLS.iter().chain(&["go", "gofmt"]).map(|t| format!("cmd/{t}")).collect();
        quiet(go(dir, &["build", "-trimpath", "-ldflags=-s -w -X=runtime.defaultGOROOT=/usr/lib/go", "-o"], true).arg(format!("{}/", out.display())).args(tools), dir)?;
        for d in ["host", "cache", "path"] { quiet(Command::new("chmod").args(["-R", "u+w"]).arg(dir.join(d)), dir).ok(); fs::remove_dir_all(dir.join(d)).ok(); }
        Ok(())
    })
}
/// `go build` for URE, of the program in a directory.
pub fn program(from: &Path, to: &Path) -> Res {
    let (at, scratch) = (cross()?, root().join("target/go"));
    fs::create_dir_all(&scratch)?;
    quiet(go(&at, &["build", "-o"], true).arg(to).arg(".").env("GOCACHE", scratch.join("cache")).env("GOPATH", scratch.join("path")), from)
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = cross()?;
    let (at, to) = (dir.join("go"), "/usr/lib/go");
    let mut f = Files::new();
    for t in ["go", "gofmt"] { f.push((format!("{to}/bin/{t}"), fs::read(dir.join("wasm").join(t))?)); }
    for t in TOOLS { f.push((format!("{to}/pkg/tool/linux_wasm/{t}"), fs::read(dir.join("wasm").join(t))?)); }
    // Tests and the sources of the tools stay away.
    add(&mut f, &at.join("src"), &format!("{to}/src"), &|p| !p.starts_with("cmd/") && !p.contains("testdata/") && !p.ends_with("_test.go"))?;
    for d in ["pkg/linux_wasm", "pkg/include", "lib/wasm", "lib/time"] { add(&mut f, &at.join(d), &format!("{to}/{d}"), &|_| true)?; }
    for n in ["VERSION", "go.env"] { f.push((format!("{to}/{n}"), fs::read(at.join(n))?)); }
    for n in ["LICENSE", "PATENTS"] { f.push((format!("/usr/share/licenses/go/{n}"), fs::read(at.join(n))?)); }
    // Of what the tools contain.
    add(&mut f, &at.join("src/cmd/vendor"), "/usr/share/licenses/go/vendor", &|p| p.rsplit('/').next().is_some_and(|n| n.starts_with("LICENSE") || n.starts_with("NOTICE")))?;
    for t in ["go", "gofmt"] { f.push((format!("/usr/bin/{t}"), crate::packages::applet(&format!("{to}/bin/{t}")))); }
    Ok((Manifest {
        name: "go".into(), version: "1.27.5".into(), title: "Go".into(),
        description: "The Go language: the compiler, the `go` command with modules from the network, gofmt and vet. It makes programs for Linux on WebAssembly, which run in URE.".into(),
        license: "BSD-3-Clause".into(), homepage: "https://go.dev".into(), ..Manifest::default()
    }, f))
}
