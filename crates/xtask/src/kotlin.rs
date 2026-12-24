//! Kotlin's compiler for the command line, as JetBrains publishes it. It runs on the package for Java.
use crate::{Res, packages::{Files, Source, add, only_entry}, python::quiet};
use pkg::Manifest;
use std::{fs, process::Command};

/// The SHA-256 that JetBrains gives beside it.
const KOTLIN: Source = Source { url: "https://github.com/JetBrains/kotlin/releases/download/v2.5.0/kotlin-compiler-2.5.0.zip", sha256: "eed3e0c994d7588d27f74e80c5623a97118006d78ed2c5bb756af97903815a27" };
const HOME: &str = "/usr/lib/kotlin";

pub fn kotlin() -> Res<(Manifest, Files)> {
    let dir = crate::unix::kept("kotlin", &[KOTLIN.sha256.as_bytes(), include_bytes!("kotlin.rs")], |dir| quiet(Command::new("unzip").arg("-q").arg(crate::packages::download(KOTLIN.url, KOTLIN.sha256)?), dir))?;
    let from = only_entry(&dir)?;
    let mut f = Files::new();
    add(&mut f, &from.join("lib"), &format!("{HOME}/lib"), &|p| !p.ends_with("-sources.jar"))?;
    add(&mut f, &from.join("bin"), &format!("{HOME}/bin"), &|p| !p.ends_with(".bat"))?;
    add(&mut f, &from.join("license"), "/usr/share/licenses/kotlin", &|_| true)?;
    f.push((format!("{HOME}/build.txt"), fs::read(from.join("build.txt"))?));
    for t in ["kotlin", "kotlinc", "kotlinc-js", "kotlinc-jvm", "kapt"] { f.push((format!("/usr/bin/{t}"), format!("#!/bin/bash\nexec {HOME}/bin/{t} \"$@\"\n").into_bytes())); }
    Ok((Manifest {
        name: "kotlin".into(), version: "2.5.0".into(), title: "Kotlin".into(),
        description: "The Kotlin language: the compiler for the JVM and for JavaScript, scripts and the interactive shell. Needs the package java.".into(),
        license: "Apache-2.0".into(), homepage: "https://kotlinlang.org".into(), ..Manifest::default()
    }, f))
}
