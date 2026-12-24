//! .NET for Linux on WebAssembly (ADR 0053): Mono's interpreter with Microsoft's own host in one program, .NET's libraries, and the SDK with C#, F# and Visual Basic.
use crate::{Res, packages::{Files, Source, add, applet, only_entry}, python::quiet, root, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, path::PathBuf, process::Command};

const RUNTIME: Source = Source { url: "https://github.com/dotnet/runtime/archive/refs/tags/v10.0.16.tar.gz", sha256: "314c0ee671b40c6eaf6c04e299164a5e35a8c8bf00ef1d67afef334859c9d172" };
/// The libraries and compilers are portable code, so they come from Microsoft's SDK, which also compiles what is C# here.
const SDK: Source = Source { url: "https://builds.dotnet.microsoft.com/dotnet/Sdk/10.0.405/dotnet-sdk-10.0.405-linux-x64.tar.gz", sha256: "503f51433c556f1e9c7dacfd2f30d0c77fa4a4d0d9fb0d80859255a15f7fd56f" };
const HOME: &str = "/usr/lib/dotnet";

fn files() -> Res<(PathBuf, PathBuf)> {
    let (cc, cxx, ours) = (crate::musl::compiler()?, crate::musl::compiler_cxx()?, root().join("sdk/dotnet"));
    let ssl = crate::tls::openssl(&(cc.clone(), fs::read(&cc)?))?;
    let icu = crate::icu::icu(&cxx)?;
    let made = kept("dotnet", &[RUNTIME.sha256.as_bytes(), SDK.sha256.as_bytes(), ssl.as_os_str().as_encoded_bytes(), icu.as_os_str().as_encoded_bytes(), &contents(&ours)?, &fs::read(&cxx)?, include_bytes!("dotnet.rs")], |dir| {
        let [theirs, source, work, out, stripped] = ["theirs", "source", "work", "out", "stripped"].map(|d| dir.join(d));
        for d in [&theirs, &source] { fs::create_dir(d)?; }
        unpack(&SDK, &theirs)?;
        unpack(&RUNTIME, &source)?;
        let source = only_entry(&source)?;
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        quiet(Command::new("bash").arg(ours.join("build.sh")).args([&source, &theirs, &ssl, &icu, &cc, &cxx, &work, &out]), dir)?;
        quiet(Command::new("bash").arg(ours.join("strip.sh")).args([&theirs, &work, &stripped]), dir)?;
        quiet(Command::new("python3").arg(ours.join("layout.py")).args([&theirs, &stripped, &out, &dir.join("dotnet")]), dir)?;
        for d in ["theirs", "source", "work", "out", "stripped"] { fs::remove_dir_all(dir.join(d))?; }
        Ok(())
    })?;
    Ok((made, icu))
}
pub fn package() -> Res<(Manifest, Files)> {
    let (made, icu) = files()?;
    let (at, mut f) = (made.join("dotnet"), crate::icu::data(&icu, "dotnet")?);
    add(&mut f, &at, HOME, &|_| true)?;
    for n in ["LICENSE.txt", "ThirdPartyNotices.txt"] { f.push((format!("/usr/share/licenses/dotnet/{n}"), fs::read(at.join(n))?)); }
    f.push(("/usr/bin/dotnet".into(), applet(&format!("{HOME}/dotnet"))));
    Ok((Manifest {
        name: "dotnet".into(), version: "10.0.405".into(), title: ".NET".into(),
        description: ".NET 10 with its SDK: C#, F# and Visual Basic, `dotnet new`, `build`, `run`, `test` and packages from NuGet. Programs run in Mono's interpreter.".into(),
        license: "MIT".into(), homepage: "https://dotnet.microsoft.com".into(), ..Manifest::default()
    }, f))
}
