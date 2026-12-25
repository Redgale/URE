//! CMake with ctest, and Ninja: with them most projects in C and C++ are built. Both for Linux (ADR 0032) and unchanged, but that CMake can also replace the runtime paths of WebAssembly programs when it installs them, as it does those of ELF (`sdk/cmake/ure.patch`).
use crate::{Res, packages::{Files, Source, add, only_entry}, python::quiet, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, path::PathBuf, process::Command, thread::available_parallelism};

/// The SHA-256 of both are those that GitHub gives.
const CMAKE: Source = Source { url: "https://github.com/Kitware/CMake/releases/download/v4.5.2/cmake-4.5.2.tar.gz", sha256: "643d30d1e939eaf827a9a8c4f1ec3ff67c2f6df9f8b90dc523f2c37eb545a2a7" };
const NINJA: Source = Source { url: "https://github.com/ninja-build/ninja/archive/refs/tags/v1.13.2.tar.gz", sha256: "974d6b2f4eeefa25625d34da3cb36bdcebe7fbce40f4c16ac0835fd1c0cbae17" };
/// Of Ninja's files in C++, those that are not for it: tests, other systems, tools of its own, and what re2c reads.
const NOT_NINJA: [&str; 11] = ["_test", "test.cc", "perftest", "win32", "browse", "includes_normalize", "msvc", "minidump", "hash_collision", "canon", ".in.cc"];

fn ninja() -> Res<PathBuf> {
    let (cxx, libc) = (crate::musl::compiler_cxx()?, crate::musl::musl()?);
    kept("ninja", &[NINJA.sha256.as_bytes(), &contents(&libc)?, &fs::read(&cxx)?, NOT_NINJA.concat().as_bytes(), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&NINJA, dir)?;
        let source = only_entry(dir)?;
        let mut files: Vec<PathBuf> = fs::read_dir(source.join("src"))?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>()?;
        files.retain(|p| { let n = p.file_name().unwrap_or_default().to_string_lossy(); n.ends_with(".cc") && !NOT_NINJA.iter().any(|w| n.contains(w)) });
        files.sort();
        // As its own CMakeLists.txt. Its folder has a getopt.h for Windows, so only names in quotation marks are looked for there.
        quiet(Command::new(&cxx).args(["-std=c++14", "-O2", "-DNDEBUG", "-DUSE_PPOLL", "-Wl,--strip-all", "-iquote", "src"]).args(&files).arg("-o").arg(dir.join("ninja")), &source)?;
        fs::copy(source.join("COPYING"), dir.join("COPYING"))?;
        Ok(fs::remove_dir_all(&source)?)
    })
}
fn cmake() -> Res<PathBuf> {
    let (cc, cxx, libc) = (crate::musl::compiler()?, crate::musl::compiler_cxx()?, crate::musl::musl()?);
    let ours = crate::root().join("sdk/cmake/ure.patch");
    kept("cmake", &[CMAKE.sha256.as_bytes(), &fs::read(&ours)?, &contents(&libc)?, &fs::read(&cxx)?, include_bytes!("cmake.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&CMAKE, dir)?;
        let (source, build) = (dir.join("cmake-4.5.2"), dir.join("build"));
        fs::create_dir(&build)?;
        patch(&source, "-p1", &ours)?;
        let mut c = Command::new("cmake");
        c.args(["-G", "Ninja", "-DCMAKE_SYSTEM_NAME=Linux", "-DCMAKE_SYSTEM_PROCESSOR=wasm32", "-DCMAKE_AR=/usr/bin/llvm-ar", "-DCMAKE_RANLIB=/usr/bin/llvm-ranlib", "-DCMAKE_BUILD_TYPE=MinSizeRel", "-DCMAKE_INSTALL_PREFIX=/usr", "-DCMAKE_EXE_LINKER_FLAGS=-Wl,--strip-all"])
            .arg(format!("-DCMAKE_C_COMPILER={}", cc.display())).arg(format!("-DCMAKE_CXX_COMPILER={}", cxx.display()))
            // Its own copies of all libraries, and nothing of the computer that builds it.
            .args(["BUILD_TESTING", "BUILD_CursesDialog", "BUILD_QtDialog", "CMAKE_USE_OPENSSL", "CMAKE_USE_SYSTEM_LIBRARIES"].map(|o| format!("-D{o}=OFF")))
            .arg(format!("-DCMAKE_FIND_ROOT_PATH={}", libc.display())).args(["INCLUDE", "LIBRARY", "PACKAGE"].map(|m| format!("-DCMAKE_FIND_ROOT_PATH_MODE_{m}=ONLY")));
        // Its probes only link: nothing runs them.
        quiet(c.arg(&source).env("STRICT_CALLS", "1"), &build)?;
        quiet(Command::new("ninja").arg(format!("-j{}", available_parallelism()?)).args(["cmake", "ctest"]), &build)?;
        for n in ["cmake", "ctest"] { fs::copy(build.join("bin").join(n), dir.join(n))?; }
        for n in ["Modules", "Templates", "LICENSE.rst"] { fs::rename(source.join(n), dir.join(n))?; }
        // Those of the libraries inside.
        fs::create_dir(dir.join("licenses"))?;
        for e in fs::read_dir(source.join("Utilities"))? {
            let e = e?; let name = e.file_name().to_string_lossy().into_owned();
            for l in ["COPYING", "LICENSE"] { let from = e.path().join(l); if from.is_file() { fs::copy(from, dir.join(format!("licenses/{}.txt", name.trim_start_matches("cm"))))?; } }
        }
        for d in [&source, &build] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}
pub fn package() -> Res<(Manifest, Files)> {
    let (dir, ninja) = (cmake()?, ninja()?);
    let mut f = Files::new();
    for (from, to) in [(dir.join("cmake"), "/usr/bin/cmake"), (dir.join("ctest"), "/usr/bin/ctest"), (ninja.join("ninja"), "/usr/bin/ninja"), (dir.join("LICENSE.rst"), "/usr/share/licenses/cmake/cmake.txt"), (ninja.join("COPYING"), "/usr/share/licenses/cmake/ninja.txt")] { f.push((to.into(), fs::read(from)?)); }
    add(&mut f, &dir.join("licenses"), "/usr/share/licenses/cmake", &|_| true)?;
    for d in ["Modules", "Templates"] { add(&mut f, &dir.join(d), &format!("/usr/share/cmake-4.5/{d}"), &|_| true)?; }
    Ok((Manifest {
        name: "cmake".into(), version: "4.5.2".into(), title: "CMake and Ninja".into(),
        description: "CMake 4.5.2 with ctest, and Ninja 1.13.2: they configure, build and test projects in C and C++: cmake -B build && cmake --build build.".into(),
        license: "BSD-3-Clause AND Apache-2.0 AND BSD-2-Clause AND MIT AND curl AND bzip2-1.0.6 AND 0BSD".into(), homepage: "https://cmake.org".into(), ..Manifest::default()
    }, f))
}
