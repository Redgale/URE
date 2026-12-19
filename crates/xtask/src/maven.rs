//! Apache Maven for URE, with a repository of what a project with JUnit tests needs to clean, compile, test, package
//! and install: programs in URE have no network, so Maven takes it all from the package.
use crate::{Res, java::BOOT, packages::{Files, Source, add, fetch, only_entry}, python::quiet, root, run, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::Path, process::Command};

const MAVEN: Source = Source { url: "https://archive.apache.org/dist/maven/maven-3/3.10.3/binaries/apache-maven-3.10.3-bin.tar.gz", sha256: "b1700e1b386c37af31b844749c33b478b7074646af6bd7f399eede47538176a1" };
const HOME: &str = "/usr/share/maven";
/// The repository is a mirror of every other one, so builds never ask the network.
const MIRROR: &str = "  <mirrors>
    <!-- URE has no network for programs: everything comes from the repository of URE's maven package. -->
    <mirror>
      <id>ure</id>
      <name>The plugins and libraries of URE's maven package</name>
      <url>file:///usr/share/maven/repository</url>
      <mirrorOf>*</mirrorOf>
    </mirror>
";

/// Every file below `dir`, as `sha256  path` lines in path order.
fn listing(dir: &Path) -> Res<String> {
    let mut files = vec![];
    add(&mut files, dir, "", &|_| true)?;
    files.sort();
    Ok(files.iter().map(|(p, b)| format!("{}  {}\n", pkg::hash(b), p.trim_start_matches('/'))).collect())
}

fn copy_dir(from: &Path, to: &Path) -> Res { run(Command::new("cp").arg("-r").arg(from).arg(to)) }

fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let from = s.find(&open)? + open.len();
    Some(s[from..from + s[from..].find(&format!("</{name}>"))?].trim())
}

/// The licences that an artifact's POM names, or its parents' POMs.
fn licenses(repo: &Path, group: &str, artifact: &str, version: &str) -> Res<Vec<String>> {
    let pom = fs::read_to_string(repo.join(group.replace('.', "/")).join(artifact).join(version).join(format!("{artifact}-{version}.pom")))?;
    let mut pom = pom.as_str().to_string();
    while let Some(a) = pom.find("<!--") { let Some(b) = pom[a..].find("-->") else { break }; pom.replace_range(a..a + b + 3, ""); }
    if let Some(l) = tag(&pom, "licenses") { return Ok(l.split("<name>").skip(1).filter_map(|n| n.split("</name>").next()).map(|n| n.trim().to_string()).collect()); }
    let parent = tag(&pom, "parent").ok_or(format!("{group}:{artifact}:{version} names no licence"))?;
    let get = |t| tag(parent, t).ok_or(format!("the parent of {artifact} has no {t}"));
    licenses(repo, get("groupId")?, get("artifactId")?, get("version")?)
}

fn maven_files() -> Res<std::path::PathBuf> {
    let ours = root().join("sdk/maven");
    kept("maven", &[MAVEN.sha256.as_bytes(), BOOT.sha256.as_bytes(), &contents(&ours)?, include_bytes!("maven.rs")], |dir| {
        let (dist, sample, repo, files) = (dir.join("dist"), dir.join("hello"), dir.join("repository"), dir.join("files"));
        fs::create_dir(&dist)?;
        unpack(&MAVEN, &dist)?;
        let maven = only_entry(&dist)?;
        // The sample project, built here by the same Maven with the JDK that builds Java for URE, fills the repository from Maven Central.
        copy_dir(&ours.join("hello"), &sample)?;
        quiet(Command::new(maven.join("bin/mvn")).env("JAVA_HOME", only_entry(&fetch(&BOOT)?)?).arg("-B").arg(format!("-Dmaven.repo.local={}", repo.display())).args(["clean", "install"]), &sample)?;
        // What Maven keeps about where things came from, Central's list of prefixes, which changes daily, and the sample itself.
        fs::remove_dir_all(repo.join("demo"))?;
        fs::remove_dir_all(repo.join(".meta"))?;
        let mut stale = vec![];
        add(&mut stale, &repo, "", &|p| { let n = p.rsplit('/').next().unwrap_or(p); n == "_remote.repositories" || n.ends_with(".lastUpdated") || n == "resolver-status.properties" })?;
        for (p, _) in stale { fs::remove_file(repo.join(p.trim_start_matches('/')))?; }
        // Pinned: every file must have the hash that sdk/maven/repository.txt gives.
        let have = listing(&repo)?;
        if have != fs::read_to_string(ours.join("repository.txt")).unwrap_or_default() {
            let new = root().join("target/maven-repository.txt");
            fs::write(&new, &have)?;
            return Err(format!("Maven Central gave other files than sdk/maven/repository.txt lists: what it gave is in {}", new.display()).into());
        }
        let home = files.join(HOME.trim_start_matches('/'));
        fs::create_dir_all(home.parent().ok_or("home")?)?;
        fs::rename(&maven, &home)?;
        fs::remove_dir_all(home.join("lib/ext/hazelcast")).ok();
        fs::remove_dir_all(home.join("lib/ext/redisson")).ok();
        let settings = home.join("conf/settings.xml");
        let text = fs::read_to_string(&settings)?;
        if text.matches("  <mirrors>\n").count() != 1 { return Err("settings.xml has changed: where do mirrors go?".into()); }
        fs::write(&settings, text.replace("  <mirrors>\n", MIRROR))?;
        fs::rename(&repo, home.join("repository"))?;
        fs::create_dir_all(home.join("examples"))?;
        copy_dir(&ours.join("hello"), &home.join("examples/hello"))?;
        // Licences: Maven's, its libraries' (in lib/), and those that the POMs of the repository name.
        let licenses_dir = files.join("usr/share/licenses/maven");
        fs::create_dir_all(&licenses_dir)?;
        for n in ["LICENSE", "NOTICE"] { fs::copy(home.join(n), licenses_dir.join(n))?; }
        let mut list = String::from("The repository in /usr/share/maven/repository, and the licences that each artifact's POM names:\n");
        for line in have.lines().filter(|l| l.ends_with(".jar")) {
            let path = line.split_once("  ").ok_or("listing")?.1;
            let parts: Vec<&str> = path.split('/').collect();
            let [group @ .., artifact, version, _] = &parts[..] else { continue };
            list += &format!("{}:{artifact}:{version}  {}\n", group.join("."), licenses(&home.join("repository"), &group.join("."), artifact, version)?.join(" OR "));
        }
        fs::write(licenses_dir.join("repository.txt"), list)?;
        for d in [&dist, &sample] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}

pub fn maven() -> Res<(Manifest, Files)> {
    let dir = maven_files()?;
    let mut f = vec![];
    add(&mut f, &dir.join("files"), "", &|_| true)?;
    f.push(("/usr/bin/mvn".into(), format!("#!/bin/sh\nexec {HOME}/bin/mvn \"$@\"\n").into_bytes()));
    Ok((Manifest {
        name: "maven".into(), version: "3.10.3".into(), title: "Apache Maven 3.10.3".into(),
        description: "mvn, with the plugins and libraries to clean, compile, test with JUnit 6, package and install a project, which it takes from its own repository: programs in URE have no network. Needs the java package. An example project is in /usr/share/maven/examples/hello.".into(),
        license: "Apache-2.0 AND EPL-2.0 AND MIT AND BSD-3-Clause AND BSD-2-Clause AND 0BSD AND (LGPL-3.0-or-later OR Apache-2.0) AND LicenseRef-Public-Domain".into(),
        homepage: "https://maven.apache.org/".into(), ..Manifest::default()
    }, f))
}
