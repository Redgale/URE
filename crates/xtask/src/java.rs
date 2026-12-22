//! OpenJDK 25 with HotSpot's Zero interpreter, as one static program for URE, and its class library as a runtime image (ADR 0019).
use crate::{Res, packages::{Files, Sdk, Source, add, fetch, linker, only_entry}, python::quiet, root, run, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

/// The tag is the same commit as jdk-25.0.5.1+2, hence build 2.
pub(crate) const SOURCE: Source = Source { url: "https://github.com/openjdk/jdk25u/archive/refs/tags/jdk-25.0.5.1-ga.tar.gz", sha256: "b4a28f325bc5f38f87c13489a5825613bba78a0e55ebe4202a993e982c62922e" };
/// The JDK that builds it, and that runs its tools during the build.
pub(crate) const BOOT: Source = Source { url: "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz", sha256: "760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0" };
pub const HOME: &str = "/usr/lib/jvm/java-25-openjdk";
/// Modules that need what URE does not have: agents that change classes, the serviceability agent, JFR, assistive technologies, smart cards, SCTP, native packaging.
const LEFT_OUT: &str = "java.instrument java.management.rmi java.se jdk.accessibility jdk.crypto.cryptoki jdk.editpad jdk.hotspot.agent jdk.incubator.vector jdk.internal.ed jdk.internal.le jdk.jcmd jdk.jconsole jdk.jfr jdk.jpackage jdk.jshell jdk.jstatd jdk.management jdk.management.agent jdk.management.jfr jdk.net jdk.sctp jdk.security.auth java.smartcardio";
/// What is left of the others. Graal and JVMCI are built but need compilers that Zero does not have. Each module's `requires` are among these.
const KEPT: [&str; 43] = ["java.base", "java.compiler", "java.datatransfer", "java.desktop", "java.logging", "java.management", "java.naming", "java.net.http", "java.prefs", "java.rmi", "java.scripting", "java.security.jgss", "java.security.sasl", "java.sql",
    "java.sql.rowset", "java.transaction.xa", "java.xml", "java.xml.crypto", "jdk.attach", "jdk.charsets", "jdk.compiler", "jdk.crypto.ec", "jdk.dynalink", "jdk.httpserver", "jdk.internal.jvmstat", "jdk.internal.md", "jdk.internal.opt", "jdk.jartool",
    "jdk.javadoc", "jdk.jdeps", "jdk.jdi", "jdk.jdwp.agent", "jdk.jlink", "jdk.jsobject", "jdk.localedata", "jdk.naming.dns", "jdk.naming.rmi", "jdk.nio.mapmode", "jdk.security.jgss", "jdk.unsupported", "jdk.unsupported.desktop", "jdk.xml.dom", "jdk.zipfs"];
/// URE's compiler from Java bytecode to WebAssembly, which the patch connects to Zero (ADR 0034).
const JIT: [&str; 2] = ["wasmJit_zero.cpp", "wasmJit_zero.hpp"];
/// Fonts for Java 2D and Swing, as there is no fontconfig to find others.
const FONTS: Source = Source { url: "https://github.com/dejavu-fonts/dejavu-fonts/releases/download/version_2_37/dejavu-fonts-ttf-2.37.tar.bz2", sha256: "fa9ca4d13871dd122f61258a80d01751d603b4d3ee14095d65453b4e846e17d7" };
/// The JDK's other commands are its launcher with a main class, from make/modules/*/Launcher.gmk.
const TOOLS: [(&str, &str, &str); 17] = [
    ("jar", "jdk.jartool/sun.tools.jar.Main", ""), ("jarsigner", "jdk.jartool/sun.security.tools.jarsigner.Main", ""), ("javac", "jdk.compiler/com.sun.tools.javac.Main", "--add-modules ALL-DEFAULT"),
    ("javadoc", "jdk.javadoc/jdk.javadoc.internal.tool.Main", "--add-modules ALL-DEFAULT"), ("javap", "jdk.jdeps/com.sun.tools.javap.Main", ""), ("jdb", "jdk.jdi/com.sun.tools.example.debug.tty.TTY", ""), ("jdeprscan", "jdk.jdeps/com.sun.tools.jdeprscan.Main", ""),
    ("jdeps", "jdk.jdeps/com.sun.tools.jdeps.Main", ""), ("jimage", "jdk.jlink/jdk.tools.jimage.Main", ""), ("jlink", "jdk.jlink/jdk.tools.jlink.internal.Main", "--add-modules ALL-DEFAULT"), ("jmod", "jdk.jlink/jdk.tools.jmod.Main", ""),
    ("jnativescan", "jdk.jdeps/com.sun.tools.jnativescan.Main", ""), ("jrunscript", "java.scripting/com.sun.tools.script.shell.Main", "--add-modules ALL-DEFAULT"), ("jwebserver", "jdk.httpserver/sun.net.httpserver.simpleserver.JWebServer", ""),
    ("keytool", "java.base/sun.security.tools.keytool.Main", ""), ("rmiregistry", "java.rmi/sun.rmi.registry.RegistryImpl", ""), ("serialver", "jdk.compiler/sun.tools.serialver.SerialVer", ""),
];

fn executable(at: &Path, text: &str) -> Res { fs::write(at, text)?; Ok(fs::set_permissions(at, fs::Permissions::from_mode(0o755))?) }

/// The compilers that the JDK's build calls: Clang for WebAssembly with URE's C library, which link commands as `cc` in URE does.
/// `java` is linked as `cc -rdynamic` links a program: JNI libraries that it loads use its C library, all of which it contains and exports.
fn compilers(sdk: &Sdk, dir: &Path) -> Res {
    let (ld, start, ours) = (linker()?, crate::image::start_object()?, sdk.ours.parent().expect("target/system"));
    let archives = ["libsetjmp.a", "libwasi-emulated-signal.a", "libwasi-emulated-mman.a", "libwasi-emulated-process-clocks.a", "libc.a"].map(|n| sdk.libraries.join(n)).into_iter().chain([ours.join("libure-only.a")]);
    let names = Command::new("llvm-nm").args(["--defined-only", "--extern-only", "--just-symbol-name", "--quiet"]).args(archives).output()?;
    let names: std::collections::BTreeSet<String> = String::from_utf8(names.stdout)?.lines().filter(|l| !l.is_empty() && !l.ends_with(':') && !l.contains(' ')).map(|l| format!("--export-if-defined={l}\n")).collect();
    let exports = dir.join("exports");
    fs::write(&exports, names.into_iter().collect::<String>())?;
    let (java_h, libc_h, wasi_h, lib) = (root().join("sdk/java/include"), &sdk.headers[0], &sdk.headers[1], &sdk.libraries);
    // C++ finds its own headers first, which then include those of C.
    let cxx_h = format!("-isystem '{}' -isystem '{}'", wasi_h.join("eh/c++/v1").display(), wasi_h.join("c++/v1").display());
    for (name, first, extra, compiler) in [("cc", "", "-D__linux__ -mexception-handling", "clang"), ("cxx", &*cxx_h, "-fwasm-exceptions", "clang++")] {
        executable(&dir.join(name), &format!(r#"#!/bin/sh
for a; do case $a in -c|-E|-S|-M|-MM) compile=1;; -r|-Wl,-r|-Wl,--relocatable) partial=1;; esac; done
# Options for ELF files mean nothing here.
[ "$compile" ] || for a; do shift; case $a in -Wl,--disable-new-dtags|-Wl,-rpath,*|-latomic|-fuse-ld=*|-static-libgcc|-static-libstdc++) ;; *) set -- "$@" "$a";; esac; done
set -- --target=wasm32-wasip1 -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_WASI_EMULATED_MMAN -D_GNU_SOURCE -matomics -nostdlibinc -isystem '{java_h}' {first} -isystem '{libc_h}' -isystem '{wasi_h}' -mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh=false {extra} "$@"
[ "$compile" ] && exec {compiler} "$@"
set -- -B '{ld}' --ld-path='{ld}/wasm-ld' -nostdlib "$@"
[ "$partial" ] && exec clang++ "$@"
exec clang++ -Wl,-z,stack-size=8388608 -Wl,--stack-first -Wl,--export=__stack_pointer,--export-table,--growable-table,--export-dynamic,--allow-multiple-definition,@'{exports}' -Wl,--export-if-defined=__tls_base '{lib}/crt1-command.o' '{start}' "$@" -x none \
  -L'{ours}' -L'{lib}/eh' -L'{lib}' -lc++ -lc++abi -lunwind -Wl,--whole-archive -lure-only -lsetjmp -lwasi-emulated-signal -lwasi-emulated-mman -lwasi-emulated-process-clocks -lc-all -Wl,--no-whole-archive -luremain -lc-printscan-long-double -lc '{rt}'
"#, java_h = java_h.display(), libc_h = libc_h.display(), wasi_h = wasi_h.display(), ld = ld.display(), lib = lib.display(), start = start.display(), ours = ours.display(), rt = sdk.builtins.display(),
            exports = exports.display()))?;
    }
    // libffi is URE's (sdk/libc/ffi.c). The build asks for CUPS and fontconfig, which java.desktop does not use in URE.
    for d in ["ffi/include", "ffi/lib", "stubs/include/cups", "stubs/include/fontconfig"] { fs::create_dir_all(dir.join(d))?; }
    fs::copy(root().join("sdk/libc/include/ffi.h"), dir.join("ffi/include/ffi.h"))?;
    fs::copy(ours.join("libffi.a"), dir.join("ffi/lib/libffi.a"))?;
    for h in ["cups/cups.h", "cups/ppd.h", "fontconfig/fontconfig.h"] { fs::write(dir.join("stubs/include").join(h), "/* Not used: java.desktop leaves out its printing and fontconfig in URE. */\n")?; }
    Ok(())
}

/// files/ is what the package puts into URE.
pub(crate) fn java_files() -> Res<std::path::PathBuf> {
    let sdk = Sdk::get()?;
    let ours = root().join("sdk/java");
    let fingerprint = [contents(&root().join("sdk/libc"))?, Command::new("clang").arg("--version").output()?.stdout].concat();
    kept("java", &[SOURCE.sha256.as_bytes(), BOOT.sha256.as_bytes(), FONTS.sha256.as_bytes(), &contents(&ours)?, &fingerprint, include_bytes!("java.rs")], |dir| {
        let boot = only_entry(&fetch(&BOOT)?)?;
        let (tools, build, jmods, files) = (dir.join("tools"), dir.join("build"), dir.join("jmods"), dir.join("files"));
        unpack(&SOURCE, dir)?;
        let source = only_entry(dir)?;
        for d in [&tools, &build, &jmods] { fs::create_dir(d)?; }
        // Java windows in URE use OpenJDK's lightweight toolkit, which only macOS builds: ure.patch changes it where it is used.
        let (mac, unix) = (source.join("src/java.desktop/macosx/classes/sun/lwawt"), source.join("src/java.desktop/unix/classes/sun/lwawt"));
        fs::create_dir_all(&unix)?;
        for e in fs::read_dir(&mac)? { let e = e?; if e.file_type()?.is_file() { fs::copy(e.path(), unix.join(e.file_name()))?; } }
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        for f in JIT { fs::copy(ours.join(f), source.join("src/hotspot/cpu/zero").join(f))?; }
        compilers(&sdk, &tools)?;

        let stubs = tools.join("stubs");
        let (t, b, s) = (tools.display(), boot.display(), stubs.display());
        let mut c = Command::new("bash");
        c.arg(source.join("configure")).args(["--openjdk-target=wasm32-unknown-linux-gnu", "--with-jvm-variants=zero", "--with-toolchain-type=clang", "--enable-headless-only", "--disable-warnings-as-errors",
            "--with-debug-level=release", "--with-native-debug-symbols=none", "--disable-precompiled-headers", "--with-version-pre=", "--with-version-build=2", "--with-version-opt=ure",
            "--with-freetype=bundled", "--with-zlib=bundled", "--with-libjpeg=bundled", "--with-giflib=bundled", "--with-libpng=bundled", "--with-lcms=bundled", "--with-harfbuzz=bundled",
            // Zero interprets, and URE's own compiler makes the rest faster; HotSpot's make code for processors. JVMTI, which needs services, is for debuggers (ADR 0028).
            "--with-jvm-features=cds,-jfr,-epsilongc,-g1gc,-parallelgc,-shenandoahgc,-zgc,-compiler1,-compiler2,-jvmci"])
            .arg(format!("--with-boot-jdk={b}")).arg(format!("--with-build-jdk={b}")).arg(format!("--with-libffi={t}/ffi")).arg(format!("--with-cups={s}")).arg(format!("--with-fontconfig={s}"))
            .arg(format!("CC={t}/cc")).arg(format!("CXX={t}/cxx")).args(["BUILD_CC=clang", "BUILD_CXX=clang++", "AR=llvm-ar", "NM=llvm-nm", "STRIP=llvm-strip", "OBJCOPY=llvm-objcopy", "OBJDUMP=llvm-objdump"]);
        quiet(&mut c, &build)?;
        println!("building OpenJDK (this takes long)");
        // The launcher, all classes, their data and the files that go beside them. The exploded image itself would build a shared libjvm.
        quiet(Command::new("make").args(["static-launcher", "java", "copy", "gendata", "release-file", "LOG=warn"]).arg(format!("JOBS={}", std::thread::available_parallelism()?)).arg(format!("MODULES_FILTER={LEFT_OUT}")), &build)?;

        // The classes of each module go into a runtime image (lib/modules), as jlink makes it: one file to read is much faster than many.
        let version = fs::read_to_string(build.join("jdk/release"))?.lines().find_map(|l| l.strip_prefix("JAVA_RUNTIME_VERSION=\"").map(|v| v.trim_end_matches('"').to_string())).ok_or("no version")?;
        let support = build.join("support");
        for m in KEPT {
            let mut c = Command::new(boot.join("bin/jmod"));
            c.args(["create", "--module-version", &version]).arg("--class-path").arg(build.join("jdk/modules").join(m));
            let libs = support.join("modules_libs").join(m);
            if libs.exists() {
                // What the build kept for itself, and the directory of a shared libjvm, which this JDK does not have.
                let kept_libs = jmods.join(format!("{m}.libs"));
                fs::create_dir(&kept_libs)?;
                for e in fs::read_dir(&libs)? { let e = e?; let n = e.file_name().to_string_lossy().into_owned(); if !n.starts_with("_the.") && n != "zero" { run(Command::new("cp").arg("-rL").arg(e.path()).arg(&kept_libs))?; } }
                c.arg("--libs").arg(&kept_libs);
            }
            for (option, d) in [("--config", "modules_conf"), ("--legal-notices", "modules_legal")] { let d = support.join(d).join(m); if d.exists() { c.arg(option).arg(d); } }
            // As the JDK's own build marks java.base. Its os-arch is unknown to jlink, which knows no WebAssembly.
            if m == "java.base" { c.args(["--target-platform", "linux-other"]); }
            run(c.arg(jmods.join(format!("{m}.jmod"))))?;
        }
        let home = files.join(HOME.trim_start_matches('/'));
        fs::create_dir_all(home.parent().ok_or("home")?)?;
        run(Command::new(boot.join("bin/jlink")).arg("--module-path").arg(&jmods).args(["--add-modules", &KEPT.join(","), "--output"]).arg(&home))?;
        // Programs made before Java 9 read the platform's classes from lib/rt.jar, and cannot read those of this JDK: there they
        // are, as Java 6 class files with the API only (ADR 0031).
        run(Command::new(boot.join("bin/java")).arg(ours.join("OldApi.java")).arg(&jmods).arg(home.join("lib/rt.jar")))?;
        fs::create_dir_all(home.join("bin"))?;
        // DejaVu as the logical fonts: Dialog, SansSerif, Serif, Monospaced and DialogInput.
        let fonts = dir.join("fonts");
        fs::create_dir(&fonts)?;
        unpack(&FONTS, &fonts)?;
        let dejavu = only_entry(&fonts)?;
        fs::create_dir_all(home.join("lib/fonts"))?;
        // Only the fonts that the table names, which are the logical fonts.
        let table = fs::read_to_string(ours.join("fontconfig.properties"))?;
        for f in table.lines().filter_map(|l| l.split_once("=$JRE_LIB_FONTS/")).map(|(_, f)| f) { fs::copy(dejavu.join("ttf").join(f), home.join("lib/fonts").join(f))?; }
        fs::write(home.join("lib/fontconfig.properties"), table)?;
        fs::copy(build.join("support/static-native/launcher/java"), home.join("bin/java"))?;
        // For JNI libraries of one's own.
        run(Command::new("cp").arg("-r").arg(build.join("jdk/include")).arg(&home))?;
        for (name, main, options) in TOOLS {
            let options = if options.is_empty() { String::new() } else { format!("{options} ") };
            executable(&home.join("bin").join(name), &format!("#!/bin/sh\n# The JDK's {name}: the launcher with its main class. Options that start with -J are the virtual machine's.\nvm=\nfor a do shift; case $a in -J*) vm=\"$vm ${{a#-J}}\";; *) set -- \"$@\" \"$a\";; esac; done\nexec \"${{0%/*}}/java\" $vm {options}-m {main} \"$@\"\n"))?;
        }
        let licenses = files.join("usr/share/licenses/java");
        fs::create_dir_all(&licenses)?;
        for n in ["LICENSE", "ASSEMBLY_EXCEPTION", "ADDITIONAL_LICENSE_INFO"] { fs::copy(source.join(n), licenses.join(n))?; }
        fs::copy(root().join("crates/xtask/licenses/wasi-libc.txt"), licenses.join("wasi-libc.txt"))?;
        fs::copy(dejavu.join("LICENSE"), licenses.join("dejavu-fonts.txt"))?;
        // The source of these programs: the archive, and all that was changed and done to build it.
        for f in JIT.into_iter().chain(["ure.patch"]) { fs::copy(ours.join(f), licenses.join(f))?; }
        fs::copy(ours.join("OldApi.java"), licenses.join("OldApi.java"))?;
        fs::write(licenses.join("java.rs"), include_bytes!("java.rs"))?;
        fs::write(licenses.join("SOURCE.txt"), format!("This is OpenJDK, built for URE from
  {}
  (SHA-256 {})
with the changes in ure.patch and the files wasmJit_zero.cpp and .hpp in src/hotspot/cpu/zero, by the steps in java.rs (URE's crates/xtask/src/java.rs), with the JDK
  {}
  (SHA-256 {})
lib/rt.jar is the API of these classes, written by OldApi.java.
URE's C library, which these programs contain, is in URE's sdk/libc.
", SOURCE.url, SOURCE.sha256, BOOT.url, BOOT.sha256))?;
        for d in [&source, &build, &jmods, &tools] { fs::remove_dir_all(d)?; }
        Ok(())
    })
}

pub fn java() -> Res<(Manifest, Files)> {
    let dir = java_files()?;
    let mut f = vec![];
    add(&mut f, &dir.join("files"), "", &|_| true)?;
    // The launcher finds the JDK from its own path, which a script keeps.
    for name in std::iter::once("java").chain(TOOLS.map(|t| t.0)) { f.push((format!("/usr/bin/{name}"), format!("#!/bin/sh\nexec {HOME}/bin/{name} \"$@\"\n").into_bytes())); }
    let manifest = Manifest {
        name: "java".into(), version: "25.0.5.1".into(), title: "Java (OpenJDK 25)".into(),
        description: "java, javac, jar and the JDK's other tools, with the class library, and AWT and Swing in URE windows. HotSpot's interpreter (Zero), and URE's compiler to WebAssembly for the methods that run often.".into(),
        license: "GPL-2.0-only WITH Classpath-exception-2.0 AND Bitstream-Vera".into(), homepage: "https://openjdk.org/".into(), ..Manifest::default()
    };
    // Java starts from an archive of classes that are loaded already, which only this JVM can write: it does so in URE (ADR 0036).
    let ours = root().join("sdk/java-archive");
    if !root().join("dist/ure.html").exists() { return Err("the java package needs dist/ure.html, where Java writes its archive: run `cargo xtask build` first".into()); }
    let archive = kept("java-archive", &[dir.as_os_str().as_encoded_bytes(), &contents(&ours)?], |out| {
        let without = out.join("java.urepkg");
        fs::write(&without, pkg::pack(manifest.clone(), f.clone())?)?;
        run(Command::new("node").arg(ours.join("archive.mjs")).arg(&without).arg(out.join("classes.jsa")))?;
        Ok(fs::remove_file(&without)?)
    })?;
    // Where HotSpot looks for it: beside the JVM, which is in the launcher here.
    f.push((format!("{HOME}/bin/classes.jsa"), fs::read(archive.join("classes.jsa"))?));
    Ok((manifest, f))
}
