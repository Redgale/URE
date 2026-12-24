//! The C++ runtime (libc++, libc++abi, libunwind) as code for libraries: position-independent, so that a C++ library that a
//! program loads can contain its own copy. wasi-sdk's are not, as it builds them for programs only. These are the same LLVM
//! release, configured as wasi-sdk 33 configures its own, with wasi-sdk's patches.
use crate::{Res, packages::{Sdk, Source, download, fetch, only_entry}, run, unix::{contents, kept, patch}};
use std::{fs, path::{Path, PathBuf}, process::Command};

const LLVM: Source = Source { url: "https://github.com/llvm/llvm-project/releases/download/llvmorg-22.1.0/llvm-project-22.1.0.src.tar.xz", sha256: "25d2e2adc4356d758405dd885fcfd6447bce82a90eb78b6b87ce0934bd077173" };
const PATCHES: [Source; 2] = [
    Source { url: "https://raw.githubusercontent.com/WebAssembly/wasi-sdk/wasi-sdk-33/src/llvm-pr-168449.patch", sha256: "402310bd986400bb7419b11b59f877f1b1f4306f019347822cd4ee7fb5cb2c91" },
    Source { url: "https://raw.githubusercontent.com/WebAssembly/wasi-sdk/wasi-sdk-33/src/llvm-pr-186054.patch", sha256: "be586a022221d500bc8304f8e852148b2fb4d1fd28b0368d9bc4ff6e48d187e2" },
];
/// What CMake needs to know of WASI.
const PLATFORM: Source = Source { url: "https://raw.githubusercontent.com/WebAssembly/wasi-sdk/wasi-sdk-33/cmake/Platform/WASI.cmake", sha256: "e9e87d4781d6a999ee73a1e2c19754de01415124d0cd9746898f5ee7726dc1e1" };

/// What the runtimes need of the whole project, with the patches.
fn source(dir: &Path) -> Res<PathBuf> {
    let llvm = "llvm-project-22.1.0.src";
    let parts = ["runtimes", "libcxx", "libcxxabi", "libunwind", "libc", "cmake", "llvm/cmake", "llvm/utils/llvm-lit", "third-party"];
    run(Command::new("tar").arg("xJf").arg(download(LLVM.url, LLVM.sha256)?).arg("-C").arg(dir).args(parts.map(|p| format!("{llvm}/{p}"))))?;
    let source = dir.join(llvm);
    for p in &PATCHES { patch(&source, "-p1", &download(p.url, p.sha256)?)?; }
    Ok(source)
}
const LIBRARIES: [&str; 3] = ["libc++.a", "libc++abi.a", "libunwind.a"];

/// `include/c++/v1` and `lib/` for Linux programs, on musl. `cc` is the C compiler for them (musl.rs).
pub fn linux(cc: &Path) -> Res<PathBuf> {
    let inputs: Vec<&[u8]> = [LLVM.sha256, PATCHES[0].sha256, PATCHES[1].sha256].iter().map(|s| s.as_bytes()).chain([include_bytes!("cxx.rs") as &[u8], include_bytes!("../../../sdk/cxx/tag.s")]).collect();
    let of_cc = fs::read(cc)?;
    kept("cxx-linux", &[&inputs[..], &[&of_cc[..]]].concat(), |dir| {
        let source = source(dir)?;
        let build = dir.join("build");
        fs::create_dir(&build)?;
        let on = |o: &str| format!("-D{o}=ON");
        let off = |o: &str| format!("-D{o}=OFF");
        let mut c = Command::new("cmake");
        c.current_dir(&build).args(["-G", "Ninja"]).arg(source.join("runtimes"))
            .args(["-DCMAKE_SYSTEM_NAME=Linux", "-DCMAKE_SYSTEM_PROCESSOR=wasm32", "-DCMAKE_BUILD_TYPE=Release"])
            .arg(format!("-DCMAKE_C_COMPILER={}", cc.display())).arg(format!("-DCMAKE_ASM_COMPILER={}", cc.display())).arg(format!("-DCMAKE_CXX_COMPILER={}", cc.display()))
            .arg(format!("-DCMAKE_AR={}", String::from_utf8(Command::new("which").arg("llvm-ar").output()?.stdout)?.trim()))
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", dir.display()))
            .args(["CMAKE_C_COMPILER_WORKS", "CMAKE_CXX_COMPILER_WORKS", "LLVM_COMPILER_CHECKED"].map(on))
            .args(["LIBCXX_ENABLE_SHARED", "LIBCXXABI_ENABLE_SHARED", "LIBUNWIND_ENABLE_SHARED", "LIBCXX_INCLUDE_TESTS", "LIBCXX_INCLUDE_BENCHMARKS", "LIBCXXABI_INCLUDE_TESTS", "LIBUNWIND_INCLUDE_TESTS", "LIBCXX_ENABLE_ABI_LINKER_SCRIPT", "LIBCXX_HAS_ATOMIC_LIB", "LIBCXX_HAS_GCC_LIB", "LIBCXX_HAS_GCC_S_LIB", "LIBCXXABI_HAS_GCC_LIB", "LIBCXXABI_HAS_GCC_S_LIB", "LIBCXXABI_HAS_CXA_THREAD_ATEXIT_IMPL", "LIBUNWIND_HAS_GCC_LIB", "LIBUNWIND_HAS_GCC_S_LIB"].map(off))
            .args(["LIBCXX_HAS_MUSL_LIBC", "LIBCXX_ENABLE_THREADS", "LIBCXX_HAS_PTHREAD_API", "LIBCXX_ENABLE_EXCEPTIONS", "LIBCXX_ENABLE_FILESYSTEM", "LIBCXX_USE_COMPILER_RT", "LIBCXXABI_ENABLE_EXCEPTIONS", "LIBCXXABI_ENABLE_THREADS", "LIBCXXABI_HAS_PTHREAD_API", "LIBCXXABI_USE_LLVM_UNWINDER", "LIBCXXABI_USE_COMPILER_RT", "LIBUNWIND_ENABLE_THREADS", "LIBUNWIND_USE_COMPILER_RT"].map(on))
            // Position-independent and hidden, as in `pic` below: the same files serve programs and libraries.
            .args(["CMAKE_POSITION_INDEPENDENT_CODE", "LIBCXX_HERMETIC_STATIC_LIBRARY", "LIBCXXABI_HERMETIC_STATIC_LIBRARY", "LIBUNWIND_HIDE_SYMBOLS"].map(on))
            .args(["-DLIBCXX_CXX_ABI=libcxxabi", "-DLLVM_ENABLE_RUNTIMES=libunwind;libcxx;libcxxabi"])
            .args(["-DCMAKE_C_FLAGS=-fwasm-exceptions", "-DCMAKE_ASM_FLAGS=-fwasm-exceptions", "-DCMAKE_CXX_FLAGS=-fwasm-exceptions -nostdinc++"]);
        crate::python::quiet(&mut c, &build)?;
        crate::python::quiet(Command::new("ninja").current_dir(&build).args(["install-cxx", "install-cxxabi", "install-unwind"]), &build)?;
        let (tag, asm) = (build.join("tag.o"), crate::root().join("sdk/cxx/tag.s"));
        run(Command::new("clang").args(["--target=wasm32-unknown-unknown", "-mexception-handling", "-c"]).arg(&asm).arg("-o").arg(&tag))?;
        run(Command::new("llvm-ar").arg("rs").arg(dir.join("lib/libunwind.a")).arg(&tag))?;
        fs::copy(source.join("libcxx/LICENSE.TXT"), dir.join("LICENSE.TXT"))?;
        for d in [&source, &build] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}

/// The directory with libc++.a, libc++abi.a and libunwind.a.
pub fn pic(sdk: &Sdk) -> Res<PathBuf> {
    let sysroot = only_entry(&fetch(&crate::packages::SYSROOT)?)?;
    // Rebuilt when the compiler, URE's C headers or this file change.
    let (version, ours) = (Command::new("clang").arg("--version").output()?.stdout, contents(&sdk.headers[0])?);
    let inputs: Vec<&[u8]> = [LLVM.sha256, PATCHES[0].sha256, PATCHES[1].sha256, PLATFORM.sha256, crate::packages::SYSROOT.sha256].iter().map(|s| s.as_bytes()).chain([&version[..], &ours[..], include_bytes!("cxx.rs")]).collect();
    let dir = kept("cxx-pic", &inputs, |dir| {
        let source = source(dir)?;
        let modules = dir.join("cmake/Platform");
        fs::create_dir_all(&modules)?;
        fs::copy(download(PLATFORM.url, PLATFORM.sha256)?, modules.join("WASI.cmake"))?;
        let (build, out) = (dir.join("build"), dir.join("lib"));
        fs::create_dir(&build)?;
        // As URE compiles everything, with its own C headers (errno, for one, is an ordinary variable), and so that thread-local
        // variables are real ones: Clang makes them ordinary variables unless both atomics and bulk memory are there, which wasi-sdk's
        // processor (lime1) leaves out.
        let flags = format!("--target=wasm32-wasip1 --sysroot {} -isystem {} -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -fwasm-exceptions -mllvm -wasm-use-legacy-eh=false -matomics -fPIC", sysroot.display(), sdk.headers[0].display());
        let on = |o: &str| format!("-D{o}=ON");
        let off = |o: &str| format!("-D{o}=OFF");
        let mut c = Command::new("cmake");
        c.current_dir(&build).args(["-G", "Ninja"]).arg(source.join("runtimes"))
            .args(["-DCMAKE_SYSTEM_NAME=WASI", "-DCMAKE_SYSTEM_VERSION=1", "-DCMAKE_SYSTEM_PROCESSOR=wasm32", "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_C_COMPILER=clang", "-DCMAKE_CXX_COMPILER=clang++"])
            .arg(format!("-DCMAKE_AR={}", String::from_utf8(Command::new("which").arg("llvm-ar").output()?.stdout)?.trim()))
            .arg(format!("-DCMAKE_SYSROOT={}", sysroot.display())).arg(format!("-DCMAKE_MODULE_PATH={}", dir.join("cmake").display()))
            .args(["CMAKE_C_COMPILER_WORKS", "CMAKE_CXX_COMPILER_WORKS", "LLVM_COMPILER_CHECKED", "CMAKE_POSITION_INDEPENDENT_CODE", "UNIX"].map(on))
            .args(["CMAKE_C_LINKER_DEPFILE_SUPPORTED", "CMAKE_CXX_LINKER_DEPFILE_SUPPORTED", "LIBCXX_ENABLE_SHARED", "LIBCXXABI_ENABLE_SHARED", "LIBUNWIND_ENABLE_SHARED", "LIBCXX_INCLUDE_TESTS", "LIBCXX_INCLUDE_BENCHMARKS", "LIBUNWIND_INCLUDE_TESTS"].map(off))
            // wasi-sdk 33's choices (cmake/wasi-sdk-sysroot.cmake), for the libraries with exceptions.
            .args(["LIBCXX_ENABLE_THREADS", "LIBCXX_HAS_PTHREAD_API", "LIBCXX_ENABLE_EXCEPTIONS", "LIBCXX_ENABLE_FILESYSTEM", "LIBCXXABI_ENABLE_EXCEPTIONS", "LIBCXXABI_SILENT_TERMINATE", "LIBCXXABI_ENABLE_THREADS", "LIBCXXABI_HAS_PTHREAD_API", "LIBCXXABI_USE_LLVM_UNWINDER", "LIBUNWIND_ENABLE_THREADS", "LIBUNWIND_USE_COMPILER_RT"].map(on))
            .args(["LIBCXX_HAS_EXTERNAL_THREAD_API", "LIBCXX_HAS_WIN32_THREAD_API", "LIBCXX_ENABLE_ABI_LINKER_SCRIPT", "LIBCXX_HAS_MUSL_LIBC", "LIBCXXABI_HAS_EXTERNAL_THREAD_API", "LIBCXXABI_HAS_WIN32_THREAD_API"].map(off))
            // Each library's copy stays its own: hidden, so that the linker binds calls to it inside the library instead of asking for them.
            .args(["LIBCXX_HERMETIC_STATIC_LIBRARY", "LIBCXXABI_HERMETIC_STATIC_LIBRARY", "LIBUNWIND_HIDE_SYMBOLS"].map(on))
            .args(["-DLIBCXX_CXX_ABI=libcxxabi", "-DLIBCXX_ABI_VERSION=2", "-DLLVM_ENABLE_RUNTIMES=libunwind;libcxx;libcxxabi"])
            // The sysroot's own C++ headers would come before those being built.
            .arg(format!("-DCMAKE_C_FLAGS={flags}")).arg(format!("-DCMAKE_ASM_FLAGS={flags}")).arg(format!("-DCMAKE_CXX_FLAGS={flags} -nostdinc++"));
        crate::python::quiet(&mut c, &build)?;
        crate::python::quiet(Command::new("ninja").current_dir(&build), &build)?;
        fs::create_dir(&out)?;
        for l in LIBRARIES { fs::copy(build.join("lib").join(l), out.join(l))?; }
        for d in [&source, &build] { fs::remove_dir_all(d)?; }
        Ok(())
    })?;
    Ok(dir.join("lib"))
}
