//! Kotlin's compiler for the command line, as JetBrains publishes it. It runs on the package for Java.
use crate::{Res, packages::{Files, Source, add, only_entry}, python::quiet, root, unix::{contents, kept}};
use pkg::Manifest;
use std::{fs, path::Path, process::Command};

/// The SHA-256 that JetBrains gives beside it.
const KOTLIN: Source = Source { url: "https://github.com/JetBrains/kotlin/releases/download/v2.5.0/kotlin-compiler-2.5.0.zip", sha256: "eed3e0c994d7588d27f74e80c5623a97118006d78ed2c5bb756af97903815a27" };
const HOME: &str = "/usr/lib/kotlin";

pub fn kotlin() -> Res<(Manifest, Files)> {
    let dir = kept("kotlin", &[KOTLIN.sha256.as_bytes(), include_bytes!("kotlin.rs")], |dir| quiet(Command::new("unzip").arg("-q").arg(crate::packages::download(KOTLIN.url, KOTLIN.sha256)?), dir))?;
    let from = only_entry(&dir)?;
    let mut f = Files::new();
    add(&mut f, &from.join("lib"), &format!("{HOME}/lib"), &|p| !p.ends_with("-sources.jar"))?;
    add(&mut f, &from.join("bin"), &format!("{HOME}/bin"), &|p| !p.ends_with(".bat"))?;
    add(&mut f, &from.join("license"), "/usr/share/licenses/kotlin", &|_| true)?;
    f.push((format!("{HOME}/build.txt"), fs::read(from.join("build.txt"))?));
    for t in ["kotlin", "kotlinc", "kotlinc-js", "kotlinc-jvm", "kotlinc-wasm", "kotlinr", "kapt"] { f.push((format!("/usr/bin/{t}"), format!("#!/bin/bash\nexec {HOME}/bin/{t} \"$@\"\n").into_bytes())); }
    // The archive holds classes of the class path only. The compiler's own loader (kotlin-preloader.jar) exists to start it faster, which the archive does better.
    let (_, script) = f.iter_mut().find(|(n, _)| n == &format!("{HOME}/bin/kotlinc")).ok_or("no kotlinc")?;
    let text = String::from_utf8(script.clone())?;
    let (old, new) = (r#"kotlin_app=("${KOTLIN_HOME}/lib/kotlin-preloader.jar" "org.jetbrains.kotlin.preloading.Preloader" "-cp" "${KOTLIN_HOME}/lib/kotlin-compiler.jar${additional_classpath}" $KOTLIN_COMPILER)"#,
        r#"java_args=("${java_args[@]}" "-Dkotlin.home=${KOTLIN_HOME}")
    # URE: without a word when another version of Java cannot use it.
    [[ "$JAVA_OPTS" = *Archive* || ! -f "${KOTLIN_HOME}/lib/kotlinc.jsa" ]] || java_args=("-XX:SharedArchiveFile=${KOTLIN_HOME}/lib/kotlinc.jsa" "-Xlog:cds=off" "-Xlog:aot=off" "${java_args[@]}")
    kotlin_app=("${KOTLIN_HOME}/lib/kotlin-compiler.jar${additional_classpath}" $KOTLIN_COMPILER)"#);
    if text.matches(old).count() != 1 { return Err("kotlinc is not the script that this recipe knows".into()); }
    *script = text.replace(old, new).into_bytes();
    let manifest = Manifest {
        name: "kotlin".into(), version: "2.5.0".into(), title: "Kotlin".into(),
        description: "The Kotlin language: the compiler for the JVM and for JavaScript, and for running scripts. Needs the package java.".into(),
        license: "Apache-2.0".into(), homepage: "https://kotlinlang.org".into(), ..Manifest::default()
    };
    let (ours, java) = (root().join("sdk/kotlin"), root().join("dist/java.urepkg"));
    if !java.exists() || !root().join("dist/ure.html").exists() { return Err("the kotlin package needs dist/ure.html and dist/java.urepkg, with which Kotlin writes its archive".into()); }
    let archive = kept("kotlin-archive", &[&fs::read(&java)?, KOTLIN.sha256.as_bytes(), include_bytes!("kotlin.rs"), &contents(&ours)?], |out: &Path| {
        let without = out.join("kotlin.urepkg");
        fs::write(&without, pkg::pack(manifest.clone(), f.clone())?)?;
        crate::run(Command::new("node").arg(ours.join("archive.mjs")).arg(&java).arg(&without).arg(out.join("kotlinc.jsa")))?;
        Ok(fs::remove_file(&without)?)
    })?;
    f.push((format!("{HOME}/lib/kotlinc.jsa"), fs::read(archive.join("kotlinc.jsa"))?));
    Ok((manifest, f))
}
