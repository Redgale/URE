//! OpenJFX 27 for URE (ADR 0022): JavaFX's own Gradle build with a target for URE (sdk/javafx/ure.gradle), whose native libraries
//! are WebAssembly libraries that `java` loads with `System.loadLibrary`.
use crate::{Res, packages::{Files, Sdk, Source, add, download, fetch, linker, only_entry}, python::quiet, root, run, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::Command};

const SOURCE: Source = Source { url: "https://github.com/openjdk/jfx/archive/refs/tags/27-ga.tar.gz", sha256: "7c8ec112b1959e659773605d51a960d8fb94edd856e98657f3c1b3081e4607b9" };
/// Only its header: JavaFX looks for fontconfig with dlopen, finds none in URE, and uses its own fonts' list.
const FONTCONFIG: Source = Source { url: "https://www.freedesktop.org/software/fontconfig/release/fontconfig-2.15.0.tar.xz", sha256: "63a0658d0e06e0fa886106452b58ef04f21f58202ea02a94c39de0d3335d7c0e" };
/// FFmpeg's decoders for JavaFX's avplugin (ADR 0027), signed by FFmpeg's release key (FCF9 86EA 15E6 E293 A564 4F10 B432 2F04 D676 58D8).
const FFMPEG: Source = Source { url: "https://ffmpeg.org/releases/ffmpeg-8.1.tar.xz", sha256: "b072aed6871998cce9b36e7774033105ca29e33632be5b6347f3206898e0756a" };
/// What JavaFX plays through FFmpeg: MP3 and AAC sound, and H.264 and H.265 video, in MP4 files and HTTP live streams.
const DECODERS: &str = "--enable-decoder=mp3,mp3float,aac,h264,hevc";
pub const LIB: &str = "/usr/share/openjfx/lib";

/// The compilers that the URE target names: Clang for WebAssembly with URE's C library, linking libraries as `cc -shared` does in
/// URE, each with its own C++ runtime (crates/xtask/src/cxx.rs).
fn compilers(sdk: &Sdk, dir: &Path, jni: &Path, include: &Path) -> Res {
    let (ld, pic, wasi_h, xtask) = (linker()?, crate::cxx::pic(sdk)?, &sdk.headers[1], std::env::current_exe()?);
    for (name, extra, first, compiler) in [("cc", "-mexception-handling", String::new(), "clang"), ("cxx", "-fwasm-exceptions", format!("-isystem '{}'", wasi_h.join("eh/c++/v1").display()), "clang++")] {
        let at = dir.join(name);
        fs::write(&at, format!(r#"#!/bin/sh
for a; do case $a in -c|-E|-S|-M|-MM) compile=1;; esac; [ "$prev" = -o ] && out=$a; prev=$a; done
set -- --target=wasm32-wasip1 -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_WASI_EMULATED_MMAN -D_GNU_SOURCE -D__linux__ -matomics -fPIC -fvisibility=default -nostdlibinc -I'{jni}' -I'{jni}/linux' {first} -isystem '{include}' -isystem '{libc_h}' -isystem '{wasi_h}' -isystem '{khronos}' -mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh=false {extra} "$@"
[ "$compile" ] && exec {compiler} "$@"
# What WebKit links on Linux is in java, whose exports a library's imports find when it is loaded: the JVM, and the C library's parts.
# Its library's imports are found only then, and the list of its exports is for GNU's linker, which wasm-ld is not.
x=; for a; do shift; case $x$a in -lrt|-lpthread|-ldl|*/libjvm.so|-Wl,--no-undefined|-Xlinker--no-undefined|-Wl,-version-script=*|-Wl,--version-script=*|-Xlinker-version-script=*|-Xlinker--version-script=*) x=;; -Xlinker) x=$a;; *) [ "$x" ] && set -- "$@" "$x"; set -- "$@" "$a"; x=;; esac; done
# A program, rather than a library, is one that WebKit's build reads for the offsets that its data holds, and never runs: all of it is kept.
case " $* " in *" -shared "*) ;; *) set -- "$@" -Wl,--no-gc-sections,--export-if-defined=__main_argc_argv;; esac
# As crates/cc links a library: no start, and each kind of data in a segment of its own (llvm/llvm-project#127355). Without an
# entry the linker stops exporting the constructors, which dl.c calls once the library is in place: they are named.
clang++ -B '{ld}' --ld-path='{ld}/wasm-ld' -nostdlib -nostartfiles -Wl,--no-entry,--export-if-defined=__wasm_call_ctors,--experimental-pic,--unresolved-symbols=import-dynamic,--export-if-defined=__tls_base,--extra-features=extended-const "$@" -L'{pic}' -lc++ -lc++abi -lunwind '{rt}' || exit
# And as cc leaves it, before anything is linked against it (usi::module::own_variables), with calls through pointers of another type
# as forgiving as native ones (casts.rs).
[ -z "$out" ] || exec '{xtask}' finish-library "$out"
"#, xtask = xtask.display(), jni = jni.display(), include = include.display(), libc_h = sdk.headers[0].display(), wasi_h = wasi_h.display(), ld = ld.display(), pic = pic.display(), rt = sdk.builtins.display(), khronos = root().join("sdk/c/khronos").display()))?;
        fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// JavaFX's source in dir, patched, with the tools its build runs and FFmpeg in files/, and Gradle's command for it without a task:
/// (source, tools, the JDK's source, the command).
fn tree(sdk: &Sdk, dir: &Path, java: &Path, files: &Path) -> Res<(PathBuf, PathBuf, PathBuf, Command)> {
    let ours = root().join("sdk/javafx");
    let (tools, include, jdk) = (dir.join("tools"), dir.join("tools/include"), dir.join("jdk"));
    unpack(&SOURCE, dir)?;
    let source = dir.join("jfx-27-ga");
    patch(&source, "-p1", &ours.join("ure.patch"))?;
    fs::copy(ours.join("ure.gradle"), source.join("buildSrc/ure.gradle"))?;
    fs::create_dir_all(include.join("fontconfig"))?;
    // URE's own calls, for GStreamer's audio sink, and URE's libffi, for GObject in glib-lite (ADR 0027).
    fs::copy(root().join("sdk/c/ure.h"), include.join("ure.h"))?;
    fs::create_dir_all(tools.join("ffi"))?;
    for f in ["ffi.c", "ure.h"] { fs::copy(root().join("sdk/libc").join(f), tools.join("ffi").join(f))?; }
    run(Command::new("tar").arg("xJf").arg(download(FONTCONFIG.url, FONTCONFIG.sha256)?).arg("-C").arg(&tools).args(["fontconfig-2.15.0/fontconfig/fontconfig.h", "fontconfig-2.15.0/COPYING"]))?;
    fs::rename(tools.join("fontconfig-2.15.0/fontconfig/fontconfig.h"), include.join("fontconfig/fontconfig.h"))?;
    // FreeType as OpenJDK bundles it, from the JDK's source.
    fs::create_dir(&jdk)?;
    run(Command::new("tar").arg("xzf").arg(download(crate::java::SOURCE.url, crate::java::SOURCE.sha256)?).arg("-C").arg(&jdk).args(["--wildcards", "*/src/java.desktop/share/native/libfreetype/*", "*/src/java.desktop/share/legal/freetype.md"]))?;
    let jdk = only_entry(&jdk)?;
    compilers(sdk, &tools, &java.join("files").join(&crate::java::HOME[1..]).join("include"), &include)?;
    ffmpeg(sdk, dir, &tools, files)?;

    let boot = only_entry(&fetch(&crate::java::BOOT)?)?;
    // Gradle and the build's dependencies, pinned by hash in the source (gradle/wrapper, gradle/verification-metadata.xml).
    let home = root().join("target/downloads/gradle");
    // WebKit's build runs Ruby and gperf (crates/xtask/src/host.rs).
    let path = format!("{}:{}:{}", crate::host::ruby()?.display(), crate::host::gperf()?.display(), std::env::var("PATH")?);
    let mut c = Command::new("sh");
    c.env("PATH", path).args(["./gradlew", "--no-daemon", "--console=plain", "-PCOMPILE_TARGETS=ure", "-PCOMPILE_PANGO=true", "-PINCLUDE_ES2=true", "-PCOMPILE_MEDIA=true", "-PCOMPILE_WEBKIT=true"])
        .env("JAVA_HOME", &boot).env("GRADLE_USER_HOME", &home).env("URE_TOOLS", &tools).env("URE_FREETYPE", jdk.join("src/java.desktop/share/native/libfreetype"));
    Ok((source, tools, jdk, c))
}

/// A tree to work in, as the package's build makes it: `cargo xtask javafx-tree DIR`, then Gradle's command that it prints, in DIR/jfx-27-ga.
pub fn work_tree(dir: &Path) -> Res {
    let (sdk, java) = (Sdk::get()?, crate::java::java_files()?);
    fs::create_dir_all(dir)?;
    let (source, _, _, c) = tree(&sdk, dir, &java, &dir.join("files"))?;
    let env: String = c.get_envs().filter_map(|(k, v)| Some(format!("{}='{}' ", k.to_string_lossy(), v?.to_string_lossy()))).collect();
    let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    println!("cd {} && env {env}{} {} TASK", source.display(), c.get_program().to_string_lossy(), args.join(" "));
    Ok(())
}

/// FFmpeg's libraries as JavaFX's avplugin uses them on Linux, built by the compilers above into tools/ffmpeg and installed in
/// /usr/lib of the package, where Linux has them too. URE's folders hold no links, so their names have no versions. Only what
/// is under the LGPL: no `--enable-gpl` or `--enable-nonfree`.
fn ffmpeg(sdk: &Sdk, dir: &Path, tools: &Path, files: &Path) -> Res {
    unpack(&FFMPEG, dir)?;
    let source = dir.join("ffmpeg-8.1");
    // configure finds out what the C library has by linking programs, which must fail where the C library lacks something; a library
    // links whatever it lacks as imports, to be found when it is loaded, and its math is in the C library it is loaded with. Its
    // memory is the process's, which threads share by taking turns (ADR 0018): `-pthread` would make it a shared memory.
    let ld = tools.join("ffld");
    fs::write(&ld, format!(r#"#!/bin/sh
case " $* " in *" -shared "*)
  for a; do shift; case $a in -lm|-pthread) ;; *) set -- "$@" "$a";; esac; done
  exec '{cc}' "$@";;
esac
exec clang --target=wasm32-wasip1 -B '{wl}' --ld-path='{wl}/wasm-ld' -nostdlib -Wl,--no-check-features '{libs}/crt1-command.o' "$@" '{ours}' -L'{libs}' -lc -lwasi-emulated-signal -lwasi-emulated-process-clocks -lwasi-emulated-mman '{rt}'
"#, cc = tools.join("cc").display(), wl = linker()?.display(), libs = sdk.libraries.display(), ours = sdk.ours.display(), rt = sdk.builtins.display()))?;
    fs::set_permissions(&ld, fs::Permissions::from_mode(0o755))?;
    let out = tools.join("ffmpeg");
    let mut c = Command::new("sh");
    c.arg("configure").arg(format!("--prefix={}", out.display())).args(["--enable-cross-compile", "--target-os=linux", "--arch=wasm32", "--host-cc=cc"])
        .arg(format!("--cc={}", tools.join("cc").display())).arg(format!("--cxx={}", tools.join("cxx").display())).arg(format!("--ld={}", ld.display()))
        .args(["--ar=llvm-ar", "--ranlib=llvm-ranlib", "--nm=llvm-nm", "--enable-shared", "--disable-static", "--enable-pic", "--disable-programs", "--disable-doc",
            "--disable-avdevice", "--disable-avfilter", "--disable-swresample", "--disable-network", "--disable-autodetect", "--disable-everything", "--disable-asm",
            // With threads, as JavaFX calls it from several. It decodes on one, as avplugin asks for no more.
            "--disable-debug", "--disable-stripping", DECODERS, "--enable-parser=mpegaudio,aac,h264,hevc", "--enable-demuxer=mpegts", "--enable-swscale"]);
    quiet(&mut c, &source)?;
    quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)).arg("install"), &source)?;
    let lib = files.join("usr/lib");
    fs::create_dir_all(&lib)?;
    for name in ["avutil", "avcodec", "avformat", "swscale"] { fs::copy(out.join(format!("lib/lib{name}.so")), lib.join(format!("lib{name}.so")))?; }
    let licenses = files.join("usr/share/licenses/ffmpeg");
    fs::create_dir_all(&licenses)?;
    for n in ["LICENSE.md", "COPYING.LGPLv2.1"] { fs::copy(source.join(n), licenses.join(n))?; }
    fs::write(licenses.join("SOURCE.txt"), format!("This is FFmpeg, built for URE from
  {}
  (SHA-256 {})
unchanged, by the steps in javafx.rs (URE's crates/xtask/src/javafx.rs), with only these decoders: {DECODERS}.
", FFMPEG.url, FFMPEG.sha256))?;
    fs::remove_dir_all(&source)?;
    Ok(())
}

/// files/ is what the package puts into URE.
fn javafx_files() -> Res<std::path::PathBuf> {
    let sdk = Sdk::get()?;
    let (ours, java) = (root().join("sdk/javafx"), crate::java::java_files()?);
    let version = Command::new("clang").arg("--version").output()?.stdout;
    kept("javafx", &[SOURCE.sha256.as_bytes(), FONTCONFIG.sha256.as_bytes(), FFMPEG.sha256.as_bytes(), crate::java::SOURCE.sha256.as_bytes(), &contents(&ours)?, &contents(&root().join("sdk/libc"))?, &contents(&root().join("sdk/c/khronos"))?, &fs::read(root().join("sdk/c/ure.h"))?, java.to_string_lossy().as_bytes(), &version, include_bytes!("javafx.rs"), include_bytes!("../../usi/src/module.rs"), include_bytes!("../../casts/src/library.rs"), include_bytes!("../../casts/src/lib.rs")], |dir| {
        let files = dir.join("files");
        let (source, tools, jdk, mut c) = tree(&sdk, dir, &java, &files)?;
        c.arg("sdk");
        quiet(&mut c, &source)?;


        let (built, lib) = (source.join("build/ure-sdk"), files.join(&LIB[1..]));
        fs::create_dir_all(&lib)?;
        for e in fs::read_dir(built.join("lib"))? {
            let p = e?.path();
            let mut bytes = fs::read(&p)?;
            // As `cc` leaves a library in URE: each thread gets its own thread-local variables (sdk/libc/threads.c).
            if p.extension().is_some_and(|x| x == "so") { usi::module::own_variables(&mut bytes); }
            fs::write(lib.join(p.file_name().ok_or("no name")?), bytes)?;
        }
        let licenses = files.join("usr/share/licenses/javafx");
        fs::create_dir_all(files.join("usr/share/licenses"))?;
        run(Command::new("cp").arg("-r").arg(built.join("legal")).arg(&licenses))?;
        fs::copy(source.join("LICENSE"), licenses.join("LICENSE"))?;
        fs::copy(jdk.join("src/java.desktop/share/legal/freetype.md"), licenses.join("freetype.md"))?;
        fs::copy(tools.join("fontconfig-2.15.0/COPYING"), licenses.join("fontconfig.txt"))?;
        for n in ["LLVM.txt", "wasi-libc.txt"] { fs::copy(root().join("crates/xtask/licenses").join(n), licenses.join(n))?; }
        for n in ["ure.patch", "ure.gradle"] { fs::copy(ours.join(n), licenses.join(n))?; }
        fs::write(licenses.join("javafx.rs"), include_bytes!("javafx.rs"))?;
        fs::write(licenses.join("SOURCE.txt"), format!("This is OpenJFX, built for URE from
  {}
  (SHA-256 {})
with the changes in ure.patch and the target ure.gradle, by the steps in javafx.rs (URE's crates/xtask/src/javafx.rs).
Its font library contains FreeType as OpenJDK bundles it, from
  {}
  (SHA-256 {})
", SOURCE.url, SOURCE.sha256, crate::java::SOURCE.url, crate::java::SOURCE.sha256))?;
        for d in [&source, &tools, &dir.join("jdk")] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}

pub fn javafx() -> Res<(Manifest, Files)> {
    let dir = javafx_files()?;
    let mut f = vec![];
    add(&mut f, &dir.join("files"), "", &|_| true)?;
    Ok((Manifest {
        name: "javafx".into(), version: "27".into(), title: "JavaFX 27 (OpenJFX)".into(),
        description: format!("JavaFX's modules and native libraries in {LIB}, for java --module-path {LIB} --add-modules javafx.controls, or the class path. Needs the java package. Drawn by Prism's ES2 pipeline over WebGL2 where the browser has it, and in software otherwise."),
        license: "GPL-2.0-only WITH Classpath-exception-2.0 AND LGPL-2.1-or-later AND FTL AND MIT AND Apache-2.0 WITH LLVM-exception".into(), homepage: "https://openjfx.io/".into(), ..Manifest::default()
    }, f))
}
