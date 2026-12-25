//! Ruby with its standard library, RubyGems, Bundler and the gems that come with it, for Linux (ADR 0032), with a true `fork` (ADR 0047).
use crate::{Res, packages::{Files, Source, add}, python::quiet, root, run, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// The SHA-256 that ruby-lang.org gives.
pub const RUBY: Source = Source { url: "https://cache.ruby-lang.org/pub/ruby/4.0/ruby-4.0.10.tar.gz", sha256: "b53eef3371fa5d3e3b74340edcd015f06d5d8853968d4e539a5264fce41ed9f1" };
/// How Ruby says to compile: as `cc` in URE builds for Linux.
const CC: &str = "cc";
/// What configure would find out by running programs, or believes of a processor it does not know.
const KNOWN: [(&str, &str); 10] = [("rb_cv_binary_elf", "yes"), ("ac_cv_header_elf_h", "no"), ("ac_cv_header_elf_abi_h", "no"), ("rb_cv_stack_grow_dir_wasm32", "-1"), ("rb_cv_fork_with_pthread", "yes"), ("rb_cv_localtime_overflow", "yes"),
    // They are in musl's headers, but nothing here has another stack to change to, or addresses of code.
    ("ac_cv_func_sigaltstack", "no"), ("ac_cv_func_getcontext", "no"), ("ac_cv_func_dladdr", "no"), ("ac_cv_func_backtrace", "no")];

/// zlib, libyaml and OpenSSL in one directory, with their licences.
pub fn libraries(cc: &Path) -> Res<PathBuf> {
    let of = fs::read(cc)?;
    let tls = crate::tls::openssl(&(cc.to_path_buf(), of.clone()))?;
    kept("ruby-libraries", &[crate::python::ZLIB.sha256.as_bytes(), crate::host::LIBYAML.sha256.as_bytes(), tls.as_os_str().as_encoded_bytes(), &of, include_bytes!("ruby.rs")], |dir| {
        for d in ["lib", "include", "licenses", "source"] { fs::create_dir(dir.join(d))?; }
        let source = dir.join("source");
        unpack(&crate::python::ZLIB, &source)?; unpack(&crate::host::LIBYAML, &source)?;
        let tools = |c: &mut Command, at: &Path| quiet(c.env("CC", cc).env("CHOST", "wasm32").env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").env("STRICT_CALLS", "1"), at);
        let (z, y) = (source.join("zlib-1.4"), source.join("yaml-0.2.5"));
        tools(Command::new("./configure").arg("--static"), &z)?;
        tools(Command::new("make").arg("libz.a"), &z)?;
        tools(Command::new("./configure").args(["--host=wasm32-unknown-linux-musl", "--disable-shared"]), &y)?;
        tools(Command::new("make").args(["-C", "src"]), &y)?;
        for (from, to) in [(z.join("libz.a"), "lib/libz.a"), (z.join("zlib.h"), "include/zlib.h"), (z.join("zconf.h"), "include/zconf.h"), (z.join("LICENSE"), "licenses/zlib.txt"),
            (y.join("src/.libs/libyaml.a"), "lib/libyaml.a"), (y.join("include/yaml.h"), "include/yaml.h"), (y.join("License"), "licenses/libyaml.txt"),
            (tls.join("lib/libssl.a"), "lib/libssl.a"), (tls.join("lib/libcrypto.a"), "lib/libcrypto.a"), (tls.join("LICENSE.txt"), "licenses/openssl.txt")] { fs::copy(from, dir.join(to))?; }
        quiet(Command::new("cp").arg("-r").arg(tls.join("include/openssl")).arg(dir.join("include")), dir)?;
        Ok(fs::remove_dir_all(source)?)
    })
}
/// What each of these types is, in the words of the gem `ffi`: the compiler says it, from the C library's headers.
fn types(cc: &Path, names: &str) -> Res<String> {
    const KINDS: [(&str, &str); 14] = [("char", "char"), ("signed char", "char"), ("unsigned char", "uchar"), ("short", "short"), ("unsigned short", "ushort"), ("int", "int"), ("unsigned", "uint"), ("long", "long"),
        ("unsigned long", "ulong"), ("long long", "long_long"), ("unsigned long long", "ulong_long"), ("float", "float"), ("double", "double"), ("void *", "pointer")];
    let headers: String = ["sys/types.h", "sys/socket.h", "sys/resource.h", "sys/time.h", "netinet/in.h", "stdint.h", "stddef.h", "time.h", "pthread.h", "signal.h"].iter().map(|h| format!("#include <{h}>\n")).collect();
    let ways: String = KINDS.iter().enumerate().map(|(i, (c, _))| format!("{c}: {}, ", i + 1)).collect();
    let ask = |text: &str| -> Res<Option<String>> {
        let at = root().join("target/system/ffi-types.c");
        fs::write(&at, text)?;
        let o = Command::new(cc).args(["-w", "-D_GNU_SOURCE", "-S", "-o", "-"]).arg(&at).output()?;
        Ok(o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned()))
    };
    let mut told = String::new();
    for name in names.lines() {
        // Names of the GNU C library that musl does not have are left out.
        let Some(asm) = ask(&format!("{headers}const int is = _Generic(({name}){{0}}, {ways}default: 99);\n"))? else { continue };
        let kind: usize = asm.split(".int32").nth(1).and_then(|n| n.split_whitespace().next()).and_then(|n| n.parse().ok()).ok_or_else(|| format!("what is {name}?"))?;
        if let Some((_, k)) = KINDS.get(kind - 1) { told += &format!("rbx.platform.typedef.{name} = {k}\n"); }
    }
    if !told.contains("size_t = ulong\n") && !told.contains("size_t = uint\n") { return Err("the types for ffi are missing".into()); }
    Ok(told)
}
fn files() -> Res<PathBuf> {
    let (cc, ours) = (crate::musl::compiler()?, root().join("sdk/ruby"));
    let (libs, host) = (libraries(&cc)?, crate::host::same_ruby(&RUBY)?);
    kept("ruby", &[RUBY.sha256.as_bytes(), libs.as_os_str().as_encoded_bytes(), &contents(&ours)?, &fs::read(&cc)?, include_bytes!("ruby.rs"), include_bytes!("stack.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&RUBY, dir)?;
        let (source, build) = (dir.join("ruby-4.0.10"), dir.join("build"));
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        quiet(Command::new("sh").arg(ours.join("gems.sh")).arg(&source), dir)?;
        fs::create_dir(&build)?;
        // Its garbage collector searches the stack. Its extensions try out hundreds of little programs, with all of Ruby in each. Some of its
        // code calls functions as if they had another type, but never where methods are called, which has to be fast.
        let make = |c: &mut Command| quiet(c.envs([("POINTERS_ON_STACK", "1"), ("STRICT_IN", "vm_,ractor_safe_call_cfunc_,call_cfunc_"), ("PROBES_ONLY_LINK", "1")]), &build);
        let with = libs.display();
        make(Command::new(source.join("configure")).envs(KNOWN).env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("OBJCOPY", "llvm-objcopy"), ("OBJDUMP", "llvm-objdump"), ("STRIP", "true")])
            .args(["--host=wasm32-unknown-linux-musl", "--build=x86_64-pc-linux-gnu", "--prefix=/usr", "--disable-shared", "--with-static-linked-ext", "--disable-yjit", "--disable-zjit", "--disable-install-doc", "--disable-dtrace", "--disable-pie", "--without-gmp"])
            // Fibers are threads that wait for each other. What functions take on the stack is counted generously (ure.patch).
            .args(["--with-coroutine=pthread", "LDFLAGS=-Wl,-z,stack-size=67108864", "cppflags=", "debugflags=-g0"])
            .arg(format!("--with-baseruby={}", host.join("ruby").display())).args(["openssl", "zlib", "libyaml"].map(|l| format!("--with-{l}-dir={with}"))))?;
        make(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)))?;
        // RubyGems leaves out gems whose C parts were not built. Those of these are in Ruby itself (gems.sh).
        for e in fs::read_dir(source.join(".bundle/gems"))? {
            let gem = e?.file_name().into_string().map_err(|_| "a gem's name")?;
            if !["bigdecimal-", "debug-", "nkf-", "racc-", "rbs-", "syslog-"].iter().any(|n| gem.starts_with(n)) { continue; }
            let to = build.join(".bundle/extensions/wasm32-linux-musl/4.0.0-static").join(gem);
            fs::create_dir_all(&to)?;
            fs::write(to.join("gem.build_complete"), "")?;
        }
        make(Command::new("make").arg(format!("DESTDIR={}", dir.display())).arg("install"))?;
        let usr = dir.join("usr");
        let own = usr.join("lib/ruby/4.0.0/rubygems/defaults");
        fs::create_dir_all(&own)?;
        fs::copy(ours.join("operating_system.rb"), own.join("operating_system.rb"))?;
        fs::write(own.join("ffi-types.conf"), types(&cc, &fs::read_to_string(ours.join("ffi-types.txt"))?)?)?;
        names(&build.join("libruby-static.a"), &usr.join("lib/libruby-static.a"), dir)?;
        fs::write(usr.join("bin/ruby"), crate::unix::optimize(&crate::stack::show_frames(&fs::read(build.join("ruby"))?)?)?)?;
        // What Ruby knows of this computer, it shall know of URE instead.
        let config = usr.join("lib/ruby/4.0.0/wasm32-linux-musl/rbconfig.rb");
        let text: String = fs::read_to_string(&config)?.lines().map(options).map(|l| extensions(&l).unwrap_or(l)).map(|l| l.replace(&cc.display().to_string(), CC).replace("\"llvm-", "\"") + "\n").collect();
        if text.contains(&root().display().to_string()) { return Err("rbconfig.rb names a folder of this computer".into()); }
        fs::write(&config, text)?;
        for (from, to) in [("COPYING", "COPYING"), ("BSDL", "BSDL"), ("LEGAL", "LEGAL")] { fs::copy(source.join(from), dir.join(to))?; }
        quiet(Command::new("cp").arg("-r").arg(libs.join("licenses")).arg(dir), dir)?;
        fs::remove_dir_all(&build)?;
        Ok(fs::remove_dir_all(&source)?)
    })
}
/// `mkmf` links little programs with this library to find out which functions Ruby has. It has their names, and nothing behind them.
fn names(of: &Path, to: &Path, dir: &Path) -> Res {
    let out = Command::new("llvm-nm").args(["--defined-only", "--extern-only", "--format=posix"]).arg(of).output()?;
    // Ruby brings a few functions for systems without them.
    let libc = Command::new("llvm-nm").args(["--defined-only", "--extern-only", "--format=just-symbols"]).arg(crate::musl::musl()?.join("lib/libc.a")).output()?;
    let libc: std::collections::HashSet<String> = String::from_utf8(libc.stdout)?.lines().map(String::from).collect();
    if !libc.contains("memcmp") { return Err("the C library has no memcmp".into()); }
    let mut all: Vec<(String, bool)> = String::from_utf8(out.stdout)?.lines().filter_map(|l| { let mut w = l.split(' '); Some((w.next()?.to_string(), matches!(w.next()?, "T" | "W"))) }).filter(|(n, _)| !n.contains(':') && n != "main" && !libc.contains(n)).collect();
    all.sort(); all.dedup_by(|a, b| a.0 == b.0);
    if all.len() < 2000 { return Err("Ruby's library has too few functions".into()); }
    let text: String = all.iter().enumerate().map(|(i, (n, f))| if *f { format!("__attribute__((weak)) void f{i}(void) __asm__(\"{n}\"); void f{i}(void) {{ __builtin_trap(); }}\n") } else { format!("__attribute__((weak)) int d{i} __asm__(\"{n}\") = 0;\n") }).collect();
    let (c, o) = (dir.join("names.c"), dir.join("names.o"));
    fs::write(&c, text)?; fs::remove_file(to)?;
    run(Command::new(crate::musl::compiler()?).args(["-c", "-O1", "-ffunction-sections", "-fdata-sections"]).arg(&c).arg("-o").arg(&o))?;
    run(Command::new("llvm-ar").arg("rcs").arg(to).arg(&o))?;
    fs::remove_file(c)?; Ok(fs::remove_file(o)?)
}
/// What `rbconfig.rb` says about compiling extensions.
fn extensions(line: &str) -> Option<String> {
    let (name, _) = line.trim_start().strip_prefix("CONFIG[\"")?.split_once("\"] = ")?;
    // Its garbage collector sees what an extension holds only on the C stack.
    let value = match name { "CXX" => "c++", "LDFLAGS" => "", "DLDFLAGS" => "-Wl,--pointers-on-stack", _ => return None };
    Some(format!("  CONFIG[\"{name}\"] = \"{value}\""))
}
/// The line that says how Ruby was configured, without the options that name folders of this computer. Extensions look there for theirs:
/// the gem `ffi` shall get functions made at run time from libffi. In its own way they would be machine code.
fn options(line: &str) -> String {
    let Some((before, all)) = line.split_once("CONFIG[\"configure_args\"] = \"") else { return line.into() };
    let mut kept: Vec<&str> = all.trim_end_matches('"').split("' '").map(|o| o.trim().trim_matches('\'')).filter(|o| o.starts_with("--") && !o.contains("=/")).collect();
    kept.push("--enable-libffi-alloc");
    format!("{before}CONFIG[\"configure_args\"] = \" '{}'\"", kept.join("' '"))
}
pub fn ruby() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    add(&mut f, &dir.join("usr/bin"), "/usr/bin", &|_| true)?;
    add(&mut f, &dir.join("usr/include"), "/usr/include", &|_| true)?;
    f.push(("/usr/lib/libruby-static.a".into(), fs::read(dir.join("usr/lib/libruby-static.a"))?));
    // One is for Windows; the other needs libffi.
    add(&mut f, &dir.join("usr/lib/ruby"), "/usr/lib/ruby", &|p| !["/cache/", "/fiddle-", "/win32ole-"].iter().any(|n| p.contains(n)))?;
    for l in ["COPYING", "BSDL", "LEGAL"] { f.push((format!("/usr/share/licenses/ruby/{l}"), fs::read(dir.join(l))?)); }
    add(&mut f, &dir.join("licenses"), "/usr/share/licenses/ruby", &|_| true)?;
    Ok((Manifest {
        name: "ruby".into(), version: "4.0.10".into(), title: "Ruby".into(),
        description: "The Ruby language with its standard library, irb, RubyGems, Bundler, rake, RDoc, minitest and test-unit. Also contains OpenSSL, zlib and libyaml. Gems can be installed; their parts in C are compiled in URE.".into(),
        license: "(Ruby OR BSD-2-Clause) AND Apache-2.0 AND Zlib AND MIT".into(), homepage: "https://www.ruby-lang.org".into(), ..Manifest::default()
    }, f))
}

#[cfg(test)]
mod tests {
    #[test]
    fn extensions_are_compiled_in_ure() {
        assert_eq!(super::extensions("  CONFIG[\"LDFLAGS\"] = \"-L. -rdynamic\"").unwrap(), "  CONFIG[\"LDFLAGS\"] = \"\"");
        assert_eq!(super::extensions("  CONFIG[\"MAJOR\"] = \"4\""), None);
    }
    #[test]
    fn how_ruby_was_configured_names_no_folders() {
        let line = r#"  CONFIG["configure_args"] = " '--host=wasm32' '--with-baseruby=/home/a/ruby' '--disable-shared' 'LDFLAGS=-Wl,-z' 'CC=/home/a/cc'""#;
        assert_eq!(super::options(line), r#"  CONFIG["configure_args"] = " '--host=wasm32' '--disable-shared' '--enable-libffi-alloc'""#);
        assert_eq!(super::options("  CONFIG[\"MAJOR\"] = \"4\""), "  CONFIG[\"MAJOR\"] = \"4\"");
    }
}
