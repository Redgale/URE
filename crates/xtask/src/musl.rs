//! The C library of Linux programs (ADR 0032): upstream musl with URE as its processor (sdk/musl), and Linux's headers for programs.
use crate::{Res, packages::{Files, Sdk, Source, add, download, fetch, linker, only_entry}, root, run, unix::{contents, kept}};
use std::{collections::HashSet, fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::Command, thread::available_parallelism};

const MUSL: Source = Source { url: "https://musl.libc.org/releases/musl-1.2.6.tar.gz", sha256: "d585fd3b613c66151fc3249e8ed44f77020cb5e6c1e635a616d3f9f82460512a" };
const LINUX: Source = Source { url: "https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.18.70.tar.xz", sha256: "92226180b2aebb92a50e71842f84d94d032ac5bbca38adbb9fd975ddeba4c31c" };
/// For Clang on this computer. Its driver does not link for Linux on WebAssembly, so only the compiler proper hears of it.
pub const TARGET: &str = "--target=wasm32-wasip1 -Xclang -triple -Xclang wasm32-unknown-linux-musl -matomics -mbulk-memory -mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh=false -mexception-handling";

/// A child runs in its parent's memory and on its stack until it starts a program or ends (sdk/musl/src/ure/borrow.c). To come back
/// from there, the function that makes it must be the one that calls `setjmp`. Some include this inside a C++ namespace, where a structure
/// would be another one than <setjmp.h>'s.
const CHILDREN: &str = "\
int __ure_setjmp(void *) __asm__(\"setjmp\") __attribute__((__returns_twice__));
void *__ure_child_env(void);
pid_t __ure_fork(int);
pid_t __ure_vfork(int);
#define fork() __ure_fork(__ure_setjmp(__ure_child_env()))
#define vfork() __ure_vfork(__ure_setjmp(__ure_child_env()))

";

/// `sigsetjmp` must call `setjmp` in the function that uses it as well (sdk/musl/src/signal/wasm32/siglongjmp.c).
const MASKS: &str = "\
#if defined(_POSIX_SOURCE) || defined(_POSIX_C_SOURCE) || defined(_XOPEN_SOURCE) || defined(_GNU_SOURCE) || defined(_BSD_SOURCE)
void __ure_keep_mask(sigjmp_buf, int);
#define sigsetjmp(b, keep) (__ure_keep_mask((b), (keep)), setjmp(b))
#define _setjmp(b) setjmp(b)
#define _longjmp(b, value) longjmp((b), (value))
#endif

";

/// Waiting for a thread that nobody may wait for is an error that the program hears of, as with glibc. musl ends the program.
const JOINING: [(&str, &str); 1] = [("if (state >= DT_DETACHED) a_crash();", "if (state >= DT_DETACHED) { __pthread_setcancelstate(cs, 0); return EINVAL; }")];
/// As in glibc. With 1 KB, programs that write text call the kernel so often that it takes most of their time.
const BUFFERS: [(&str, &str); 1] = [("#define BUFSIZ 1024", "#define BUFSIZ 8192")];
/// A name lookup whose questions nobody could take, because there is no network, fails at once instead of after 5 seconds or more.
const ASKING: [(&str, &str); 2] = [
    ("\t\t\t/* Query all configured namservers in parallel */\n", "\t\t\tint sent = 0;\n"),
    ("\t\t\t\t\t\tsendto(fd, queries[i],\n\t\t\t\t\t\t\tqlens[i], MSG_NOSIGNAL,\n\t\t\t\t\t\t\t(void *)&ns[j], sl);\n\t\t\tt1 = t2;\n",
     "\t\t\t\t\t\tsent |= sendto(fd, queries[i],\n\t\t\t\t\t\t\tqlens[i], MSG_NOSIGNAL,\n\t\t\t\t\t\t\t(void *)&ns[j], sl) >= 0;\n\t\t\tif (!sent) goto out;\n\t\t\tt1 = t2;\n"),
];

fn make(dir: &Path) -> Command { let mut c = Command::new("make"); c.current_dir(dir).arg("--silent").arg(format!("-j{}", available_parallelism().map_or(4, |n| n.get()))); c }
fn copy(from: &Path, to: &Path) -> Res { run(Command::new("cp").arg("-r").arg(from).arg(to)) }

/// `include/` and `lib/`.
pub fn musl() -> Res<PathBuf> { build("musl", TARGET) }
fn build(name: &str, target: &str) -> Res<PathBuf> {
    let (source, port) = (only_entry(&fetch(&MUSL)?)?, root().join("sdk/musl"));
    let version = Command::new("clang").arg("--version").output()?.stdout;
    kept(name, &[MUSL.sha256.as_bytes(), target.as_bytes(), &version, &contents(&port)?, [&ASKING[..], &JOINING[..], &BUFFERS[..]].concat().iter().map(|(a, b)| [*a, *b].concat()).collect::<String>().as_bytes()], |out| {
        let work = out.join("source");
        copy(&source, &work)?;
        copy(&port.join("."), &work)?;
        for (name, more) in [("unistd.h", CHILDREN), ("setjmp.h", MASKS)] {
            let at = work.join("include").join(name);
            let text = fs::read_to_string(&at)?;
            let end = text.rfind("#ifdef __cplusplus\n}").ok_or_else(|| format!("the end of {name}"))?;
            fs::write(&at, format!("{}{more}{}", &text[..end], &text[end..]))?;
        }
        for (file, changes) in [("src/network/res_msend.c", &ASKING[..]), ("src/thread/pthread_join.c", &JOINING[..]), ("include/stdio.h", &BUFFERS[..])] {
            let at = work.join(file);
            let mut text = fs::read_to_string(&at)?;
            for (from, to) in changes { if text.matches(from).count() != 1 { return Err(format!("musl's {file} has changed: {from}").into()); } text = text.replace(from, to); }
            fs::write(&at, text)?;
        }
        fs::write(work.join("config.mak"), format!("ARCH = wasm32\nsrcdir = .\nprefix = {}\nCC = clang {target} -nostdlibinc\nCFLAGS = -O2 -fno-builtin -Wno-everything -Werror=implicit-function-declaration\nCFLAGS_AUTO = -pipe\nAR = llvm-ar\nRANLIB = llvm-ranlib\n", out.display()))?;
        run(make(&work).args(["lib/libc.a", "lib/crt1.o", "lib/crtn.o", "install-headers"]).stdout(std::process::Stdio::null()))?;
        fs::create_dir_all(out.join("lib"))?;
        for f in ["libc.a", "crt1.o", "crtn.o"] { fs::copy(work.join("lib").join(f), out.join("lib").join(f))?; }
        // These choose between the kinds of `main`. A program that contains all of libc.a must not get both.
        let start = ["main_argc_argv.o", "main_void.o"].map(|o| work.join("obj/src/ure").join(o));
        run(Command::new("llvm-ar").arg("rcs").arg(out.join("lib/libstart.a")).args(&start))?;
        run(Command::new("llvm-ar").arg("d").arg(out.join("lib/libc.a")).args(start.iter().filter_map(|p| p.file_name())))?;
        // A name that is only used here, as that of a call to URE, would be the program's as soon as it has one of its own.
        let names = |more: &[&str]| -> Res<HashSet<String>> { Ok(String::from_utf8_lossy(&Command::new("llvm-nm").args(["--quiet", "--extern-only", "--format=just-symbols"]).args(more).args(["libc.a", "libstart.a", "crt1.o", "crtn.o"]).current_dir(out.join("lib")).output()?.stdout).lines().map(String::from).collect()) };
        let defined = names(&["--defined-only"])?;
        let taken: Vec<String> = names(&["--undefined-only"])?.into_iter().filter(|n| !defined.contains(n) && !n.starts_with('_') && !n.starts_with("ure_") && !n.ends_with(':') && !n.is_empty() && n != "main").collect();
        if defined.is_empty() || !taken.is_empty() { return Err(format!("the C library takes names that belong to programs: {taken:?}").into()); }
        // Their functions are in libc.a, as everywhere with musl.
        for l in ["m", "rt", "pthread", "crypt", "util", "xnet", "resolv", "dl"] { fs::write(out.join(format!("lib/lib{l}.a")), "!<arch>\n")?; }
        fs::copy(work.join("COPYRIGHT"), out.join("COPYRIGHT"))?;
        Ok(fs::remove_dir_all(&work)?)
    })
}
/// The kernel's headers for programs, as its own build makes them. Those for a processor are RISC-V's, whose 32-bit kind URE's
/// system calls follow.
pub fn linux_headers() -> Res<PathBuf> {
    kept("linux-headers", &[LINUX.sha256.as_bytes()], |out| {
        let archive = download(LINUX.url, LINUX.sha256)?;
        let work = out.join("source");
        fs::create_dir_all(&work)?;
        run(Command::new("tar").arg("xJf").arg(&archive).arg("-C").arg(&work).arg("--strip-components=1"))?;
        run(make(&work).args(["ARCH=riscv", "headers"]))?;
        let mut f = Files::new();
        // musl has its own <scsi/...>.
        add(&mut f, &work.join("usr/include"), "", &|p| p.ends_with(".h") && !p.starts_with("scsi/"))?;
        for (name, data) in f { let to = out.join("include").join(name.trim_start_matches('/')); fs::create_dir_all(to.parent().ok_or("no parent")?)?; fs::write(to, data)?; }
        for n in ["COPYING", "LICENSES/exceptions/Linux-syscall-note"] { fs::copy(work.join(n), out.join(n.rsplit('/').next().unwrap_or(n)))?; }
        Ok(fs::remove_dir_all(&work)?)
    })
}
/// A compiler for Linux programs on this computer, with the options of URE's `cc --target=wasm32-linux-musl`.
pub fn compiler() -> Res<PathBuf> {
    let (musl, linux, sdk, ld) = (musl()?, linux_headers()?, Sdk::get()?, linker()?);
    let at = root().join("target/system/linux-cc");
    fs::write(&at, format!(r#"#!/bin/sh
for a; do case $a in -c|-E|-S|-M|-MM) compile=1;; -shared) shared=1;; -rdynamic|-Wl,--export-dynamic|-Wl,-E) loads=1;; esac; done
# Options for ELF, which URE's cc leaves out as well, and one that would share the memory between workers.
for a; do shift; case $a in -Wl,--start-group|-Wl,--end-group|-Wl,--as-needed|-Wl,--no-as-needed|-Wl,--no-undefined) ;; -pthread) set -- "$@" -D_REENTRANT;; -rdynamic) ;; *) set -- "$@" "$a";; esac; done
set -- {TARGET} -O2 -fvisibility=default -nostdlibinc -isystem '{musl}/include' -idirafter '{}' "$@"
[ "$compile" ] && exec clang "$@"
# As URE's cc, it makes calls through pointers of another type work (crates/casts), unless they have to be as fast as they can, and `fork`.
# A build that only wants to know what links, and never runs its probes, says so by PROBES_ONLY_LINK. Garbage collectors that search the stack
# for whatever looks like a pointer ask for POINTERS_ON_STACK: WebAssembly keeps variables elsewhere.
for a; do [ "$prev" = -o ] && out=$a; prev=$a; done
# Libraries for dlopen, and programs that load them: as in crates/cc.
if [ "$shared" ]; then
  clang -Wno-unused-command-line-argument -B '{ld}' --ld-path='{ld}/wasm-ld' -nostdlib -Wl,--no-entry,--export-if-defined=__wasm_call_ctors,--experimental-pic,--unresolved-symbols=import-dynamic,--export-if-defined=__tls_base,--extra-features=extended-const "$@" -x none '{}' || exit
  exec '{xtask}' finish-library "${{out:-a.out}}"
fi
[ "$loads" ] && set -- "$@" -Wl,--export-all,--export-table,--growable-table,--allow-multiple-definition,--export-if-defined=__c_longjmp,--export-if-defined=__cpp_exception,--whole-archive '{}/libsetjmp.a' '{musl}/lib/libc.a' -Wl,--no-whole-archive
clang -Wno-unused-command-line-argument -B '{ld}' --ld-path='{ld}/wasm-ld' -nostdlib -Wl,-z,stack-size=8388608 -Wl,--stack-first -Wl,--export=__stack_pointer -Wl,--export-if-defined=__tls_base '{musl}/lib/crt1.o' "$@" -x none -L'{musl}/lib' '{}/libsetjmp.a' -lstart -lc '{}' '{musl}/lib/crtn.o' || exit
case " $* " in *" -shared "*|*" -r "*) exit;; esac
[ "$PROBES_ONLY_LINK" ] && case ${{out##*/}} in conftest*) exit;; esac
[ "$STRICT_CALLS" ] || exec '{xtask}' finish-program "${{out:-a.out}}"
"#, linux.join("include").display(), sdk.builtins.display(), sdk.libraries.display(), sdk.libraries.display(), sdk.builtins.display(), musl = musl.display(), ld = ld.display(), xtask = std::env::current_exe()?.display()))?;
    fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
    Ok(at)
}
/// What the last steps of these compilers depend on, besides their text.
pub const LAST_STEPS: &str = concat!(include_str!("../../casts/src/fork.rs"), include_str!("../../casts/src/spill.rs"), include_str!("../../casts/src/program.rs"), include_str!("../../usi/src/module.rs"), include_str!("unix.rs"));
/// The same for C++, with libc++ (cxx.rs) and exceptions.
pub fn compiler_cxx() -> Res<PathBuf> {
    let cc = compiler()?;
    let cxx = crate::cxx::linux(&cc)?;
    let at = root().join("target/system/linux-c++");
    let text = fs::read_to_string(&cc)?.replace("\nset -- ", "\nset -- -fwasm-exceptions -nostdinc++ ").replace(" -isystem '", &format!(" -isystem '{}/include/c++/v1' -isystem '", cxx.display()))
        .replace("exec clang ", "exec clang++ ").replace("\nclang ", "\nclang++ ").replace(" -x none -L", &format!(" -x none -L'{}/lib' -lc++ -lc++abi -lunwind -L", cxx.display()));
    fs::write(&at, text)?;
    fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
    Ok(at)
}
const FASTFETCH: Source = Source { url: "https://github.com/fastfetch-cli/fastfetch/archive/refs/tags/2.72.0.tar.gz", sha256: "7d5964e7e91a2bc04725cf8fb7f4b0481d528e797dbf2ef60a095cc1b82123e7" };
/// Libraries that fastfetch would load with `dlopen`, which programs for Linux cannot do yet.
const WITHOUT: &str = "VULKAN WAYLAND XCB_RANDR XRANDR DRM VADRM VAX11 VDPAU GIO DCONF EET DBUS SQLITE3 RPM EGL GLX OPENCL FREETYPE ELF IMAGE_LOGO IMAGEMAGICK7 IMAGEMAGICK6 SIXEL CHAFA ZLIB LUA LIBZFS";
/// fastfetch for tests, from its unmodified source: it asks for nearly everything that a system says of itself.
pub fn fastfetch() -> Res<PathBuf> {
    let (source, cc) = (only_entry(&fetch(&FASTFETCH)?)?, compiler()?);
    let made = kept("fastfetch", &[FASTFETCH.sha256.as_bytes(), WITHOUT.as_bytes(), &fs::read(&cc)?], |out| {
        let work = out.join("build");
        let mut c = Command::new("cmake");
        c.arg("-S").arg(&source).arg("-B").arg(&work).arg(format!("-DCMAKE_C_COMPILER={}", cc.display()));
        c.args(["-DCMAKE_SYSTEM_NAME=Linux", "-DCMAKE_SYSTEM_PROCESSOR=wasm32", "-DCMAKE_AR=/usr/bin/llvm-ar", "-DCMAKE_RANLIB=/usr/bin/llvm-ranlib", "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_FLASHFETCH=OFF", "-DBUILD_TESTS=OFF", "-DCMAKE_FIND_ROOT_PATH=/nonexistent", "-DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY"]);
        c.args(WITHOUT.split(' ').map(|w| format!("-DENABLE_{w}=OFF")));
        run(c.stdout(std::process::Stdio::null()))?;
        run(make(&work).stdout(std::process::Stdio::null()))?;
        fs::copy(work.join("fastfetch"), out.join("fastfetch"))?;
        Ok(fs::remove_dir_all(&work)?)
    })?;
    Ok(made.join("fastfetch"))
}
/// What the package `clang` has for Linux programs. `setjmp` comes with the C library for WASI, and asks nothing of either.
/// libffi for Linux programs: the same as for WASI, whose calls into the browser are the same.
fn ffi() -> Res<PathBuf> {
    let (cc, own) = (compiler()?, root().join("sdk/libc"));
    let parts = ["ffi.c", "ure.h", "include/ffi.h"].map(|n| own.join(n));
    kept("ffi-linux", &[&fs::read(&cc)?, &fs::read(&parts[0])?, &fs::read(&parts[1])?, &fs::read(&parts[2])?], |out| {
        fs::copy(&parts[2], out.join("ffi.h"))?;
        run(Command::new(&cc).args(["-O2", "-fPIC", "-Wall", "-Werror", "-c", "-I"]).arg(out).arg(&parts[0]).arg("-o").arg(out.join("ffi.o")))?;
        run(Command::new("llvm-ar").arg("rcs").arg(out.join("libffi.a")).arg(out.join("ffi.o")))
    })
}
/// Puts libffi where a build finds it. In URE it comes with the compiler.
pub fn own_ffi(include: &std::path::Path, lib: &std::path::Path) -> Res {
    let ffi = ffi()?;
    fs::copy(ffi.join("ffi.h"), include.join("ffi.h"))?;
    fs::copy(ffi.join("libffi.a"), lib.join("libffi.a"))?;
    Ok(fs::write(lib.join("pkgconfig/libffi.pc"), FFI_PC)?)
}
const FFI_PC: &str = "Name: libffi\nDescription: Library supporting Foreign Function Interfaces\nVersion: 3.4.6\nLibs: -lffi\nCflags:\n";
pub fn files(setjmp: &Path) -> Res<Files> {
    let (musl, linux, mut f) = (musl()?, linux_headers()?, Files::new());
    add(&mut f, &linux.join("include"), "/usr/include/wasm32-linux-musl", &|_| true)?;
    // Where both have a header, musl's is the one that fits its structures.
    let mut own = Files::new();
    add(&mut own, &musl.join("include"), "/usr/include/wasm32-linux-musl", &|_| true)?;
    let names: std::collections::HashSet<_> = own.iter().map(|(n, _)| n.clone()).collect();
    f.retain(|(n, _)| !names.contains(n));
    f.extend(own);
    add(&mut f, &musl.join("lib"), "/usr/lib/wasm32-linux-musl", &|_| true)?;
    f.push(("/usr/lib/wasm32-linux-musl/libsetjmp.a".into(), fs::read(setjmp)?));
    let ffi = ffi()?;
    f.push(("/usr/lib/wasm32-linux-musl/libffi.a".into(), fs::read(ffi.join("libffi.a"))?));
    f.push(("/usr/include/wasm32-linux-musl/ffi.h".into(), fs::read(ffi.join("ffi.h"))?));
    f.push(("/usr/lib/pkgconfig/libffi.pc".into(), FFI_PC.into()));
    f.push(("/usr/share/licenses/clang/musl.txt".into(), fs::read(musl.join("COPYRIGHT"))?));
    f.push(("/usr/share/licenses/clang/linux-headers.txt".into(), [fs::read(linux.join("COPYING"))?, fs::read(linux.join("Linux-syscall-note"))?].concat()));
    Ok(f)
}
