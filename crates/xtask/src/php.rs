//! PHP with the extensions that most programs want, and Composer, for Linux (ADR 0032), with a true `fork` (ADR 0047).
use crate::{Res, packages::{Files, Source, download, only_entry}, python::quiet, root, unix::{contents, kept, patch, unpack}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command, thread::available_parallelism};

/// The SHA-256 that php.net gives.
pub const PHP: Source = Source { url: "https://www.php.net/distributions/php-8.6.1.tar.xz", sha256: "0f10e14e6ba8727db99623ec63f71db63f7057bb64553b6da5b6332673cb95dd" };
/// From GitHub, as the next three: the SHA-256 that it, or the project beside its release, gives.
const COMPOSER: Source = Source { url: "https://github.com/composer/composer/releases/download/2.11.4/composer.phar", sha256: "564e8ef1c09f08d3e3244b652e61379ee5153a8ea014debce0490ac9f81ec8de" };
pub const CURL: Source = Source { url: "https://github.com/curl/curl/releases/download/curl-8_24_0/curl-8.24.0.tar.xz", sha256: "fc2186817a3966cc99567da5d7284bcd5ed0538d654a634f666ebeeeebe4b174" };
const LIBZIP: Source = Source { url: "https://github.com/nih-at/libzip/releases/download/v1.12.1/libzip-1.12.1.tar.xz", sha256: "c40062022a1963c80573d48f6070792297cecd7c6bffe3aefcac0d8b9bee8913" };
const ONIGURUMA: Source = Source { url: "https://github.com/kkos/oniguruma/releases/download/v6.9.10/onig-6.9.10.tar.gz", sha256: "2a5cfc5ae259e4e97f86b68dfffc152cdaffe94e2060b770cb827238d769fc05" };
/// From GNOME, which gives this SHA-256.
pub const LIBXML: Source = Source { url: "https://download.gnome.org/sources/libxml2/2.15/libxml2-2.15.4.tar.xz", sha256: "98087fd181d9070724f3fbc65c7377db03038eb92bd882374daff44940138821" };
/// What configure would find out by running programs.
const KNOWN: [(&str, &str); 9] = [("ac_cv_func_getcontext", "yes"), ("php_cv_func_clock_get_time", "yes"), ("php_cv_func_ptrace", "no"), ("ac_cv_c_bigendian_php", "no"), ("php_cv_type_cookie_off64_t", "no"),
    ("php_cv_func_pwrite", "yes"), ("php_cv_func_pread", "yes"), ("php_cv_have_stack_limit", "yes"), ("ac_cv_func_fnmatch_works", "yes")];
const HOST: &str = "--host=wasm32-unknown-linux-musl";

/// The libraries in one directory, with their licences and with what `pkg-config` says of them.
pub fn libraries(cc: &Path) -> Res<PathBuf> {
    let (of, base, sqlite) = (fs::read(cc)?, crate::ruby::libraries(cc)?, &crate::python::SQLITE);
    let sums = [&CURL, &LIBZIP, &ONIGURUMA, &LIBXML, sqlite].map(|s| s.sha256).join(" ");
    kept("php-libraries", &[sums.as_bytes(), base.as_os_str().as_encoded_bytes(), &of, include_bytes!("php.rs")], |dir| {
        for d in ["include", "lib/pkgconfig", "licenses", "source"] { fs::create_dir_all(dir.join(d))?; }
        for d in ["include", "lib", "licenses"] { quiet(Command::new("cp").arg("-r").arg(base.join(d)).arg(dir), dir)?; }
        let at = dir.display().to_string();
        for (name, version, libs) in [("zlib", "1.4", "-lz"), ("libcrypto", "3.5.10", "-lcrypto"), ("libssl", "3.5.10", "-lssl -lcrypto"), ("openssl", "3.5.10", "-lssl -lcrypto"), ("sqlite3", "3.55.0", "-lsqlite3 -lm")] {
            fs::write(dir.join(format!("lib/pkgconfig/{name}.pc")), format!("Name: {name}\nDescription: {name}\nVersion: {version}\nCflags: -I{at}/include\nLibs: -L{at}/lib {libs}\n"))?;
        }
        let source = |name: &str, s: &Source, licence: &str| -> Res<PathBuf> {
            let d = dir.join("source").join(name);
            fs::create_dir(&d)?;
            if s.url.ends_with(".zip") { quiet(Command::new("unzip").arg("-q").arg(download(s.url, s.sha256)?), &d)?; } else { unpack(s, &d)?; }
            let d = only_entry(&d)?;
            if !licence.is_empty() { fs::copy(d.join(licence), dir.join(format!("licenses/{name}.txt")))?; }
            Ok(d)
        };
        let jobs = format!("-j{}", available_parallelism()?);
        let run = |c: &mut Command, in_: &Path| quiet(c.env("CC", cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm"), ("CFLAGS", "-O2"), ("STRICT_CALLS", "1"), ("PROBES_ONLY_LINK", "1")]).env("PKG_CONFIG_LIBDIR", dir.join("lib/pkgconfig")), in_);
        let made = |at: &Path| run(Command::new("make").arg(&jobs), at).and_then(|()| run(Command::new("make").arg("install"), at));
        let prefix = format!("--prefix={at}");
        for (name, from, licence, options) in [
            ("libxml2", &LIBXML, "Copyright", &["--without-python", "--without-modules", "--without-threads"][..]),
            ("oniguruma", &ONIGURUMA, "COPYING", &[]),
            ("curl", &CURL, "COPYING", &["--with-openssl={}", "--with-zlib={}", "--without-libpsl", "--without-brotli", "--without-zstd", "--without-nghttp2", "--without-libidn2", "--without-libssh2", "--disable-ldap", "--disable-manual", "--disable-docs",
                "--with-ca-bundle=/etc/ssl/certs/ca-certificates.crt"]),
        ] {
            let s = source(name, from, licence)?;
            run(Command::new("./configure").args([HOST, &prefix, "--disable-shared"]).args(options.iter().map(|o| o.replace("{}", &at))), &s)?;
            made(&s)?;
        }
        let s = source("libzip", &LIBZIP, "LICENSE")?;
        let build = s.join("made"); fs::create_dir(&build)?;
        run(Command::new("cmake").arg("..").args(["-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_SYSTEM_NAME=Linux", "-DCMAKE_SYSTEM_PROCESSOR=wasm32", "-DCMAKE_AR=/usr/bin/llvm-ar", "-DCMAKE_RANLIB=/usr/bin/llvm-ranlib", "-DCMAKE_INSTALL_LIBDIR=lib", "-DBUILD_SHARED_LIBS=OFF"])
            .args([format!("-DZLIB_LIBRARY={at}/lib/libz.a"), format!("-DZLIB_INCLUDE_DIR={at}/include"), format!("-DCMAKE_INSTALL_PREFIX={at}")])
            .args(["BZIP2", "LZMA", "ZSTD", "OPENSSL", "GNUTLS", "MBEDTLS", "COMMONCRYPTO"].map(|o| format!("-DENABLE_{o}=OFF"))).args(["TOOLS", "REGRESS", "EXAMPLES", "DOC", "OSSFUZZ"].map(|o| format!("-DBUILD_{o}=OFF"))), &build)?;
        made(&build)?;
        let s = source("sqlite", sqlite, "")?;
        run(Command::new(cc).args(["-O2", "-DSQLITE_ENABLE_FTS5", "-DSQLITE_ENABLE_COLUMN_METADATA", "-DSQLITE_ENABLE_MATH_FUNCTIONS", "-DSQLITE_OMIT_LOAD_EXTENSION", "-DHAVE_USLEEP", "-c", "sqlite3.c"]), &s)?;
        run(Command::new("llvm-ar").arg("rcs").arg(dir.join("lib/libsqlite3.a")).arg("sqlite3.o"), &s)?;
        for h in ["sqlite3.h", "sqlite3ext.h"] { fs::copy(s.join(h), dir.join("include").join(h))?; }
        fs::write(dir.join("licenses/sqlite.txt"), "SQLite is in the public domain: https://www.sqlite.org/copyright.html\n")?;
        // This directory gets another name when it is complete.
        for f in fs::read_dir(dir.join("lib/pkgconfig"))? { let f = f?.path(); fs::write(&f, fs::read_to_string(&f)?.replace(&at, "${pcfiledir}/../.."))?; }
        Ok(fs::remove_dir_all(dir.join("source"))?)
    })
}
fn files() -> Res<PathBuf> {
    let (cc, ours) = (crate::musl::compiler()?, root().join("sdk/php"));
    let libs = libraries(&cc)?;
    kept("php", &[PHP.sha256.as_bytes(), libs.as_os_str().as_encoded_bytes(), &contents(&ours)?, &fs::read(&cc)?, include_bytes!("php.rs"), include_bytes!("stack.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&PHP, dir)?;
        let (source, build) = (dir.join("php-8.6.1"), dir.join("build"));
        patch(&source, "-p1", &ours.join("ure.patch"))?;
        fs::create_dir(&build)?;
        // Its interpreter calls functions of the right type, and has to be fast. What it calls may do as it likes.
        let make = |c: &mut Command| quiet(c.env("STRICT_IN", "execute_ex,ZEND_").env("PROBES_ONLY_LINK", "1").env("PKG_CONFIG", "pkg-config --static").env("PKG_CONFIG_LIBDIR", libs.join("lib/pkgconfig")), &build);
        make(Command::new(source.join("configure")).envs(KNOWN).env("CC", &cc).envs([("AR", "llvm-ar"), ("RANLIB", "llvm-ranlib"), ("NM", "llvm-nm")])
            .args([HOST, "--build=x86_64-pc-linux-gnu", "--prefix=/usr", "--with-config-file-path=/etc", "--with-config-file-scan-dir=/etc/php.d", "--disable-cgi", "--disable-phpdbg", "--without-pear"])
            // Nothing here makes machine code, or has registers to reserve.
            .args(["--disable-opcache-jit", "--without-pcre-jit", "--disable-gcc-global-regs", "--disable-huge-code-pages"])
            .args(["bcmath", "calendar", "exif", "ftp", "mbstring", "pcntl", "sockets", "soap", "mysqlnd"].map(|e| format!("--enable-{e}")))
            .args(["mysqli", "pdo-mysql=mysqlnd", "pdo-sqlite", "sqlite3", "openssl", "zlib", "zip", "curl"].map(|e| format!("--with-{e}"))))?;
        // How it was configured is in the program and in a header. Nobody needs the folders of this computer.
        let defs = build.join("main/build-defs.h");
        fs::write(&defs, fs::read_to_string(&defs)?.replace(&root().display().to_string(), "/ure"))?;
        // Extensions use its functions (ADR 0055).
        make(Command::new("make").arg(format!("-j{}", available_parallelism()?)).arg("PHP_RPATHS=-rdynamic"))?;
        make(Command::new("make").args(["PHP_RPATHS=-rdynamic", "install-headers", "install-build", "install-programs"]).arg(format!("INSTALL_ROOT={}", dir.join("installed").display())))?;
        for f in ["phpize", "php-config"] {
            let at = dir.join("installed/usr/bin").join(f);
            let text: String = fs::read_to_string(&at)?.lines().map(|l| if l.starts_with("configure_options=") { "configure_options=\"\"" } else if l.starts_with("ldflags=") { "ldflags=\"\"" } else if l.starts_with("libs=") { "libs=\"\"" } else { l }).map(|l| l.to_string() + "\n").collect();
            fs::write(at, text)?;
        }
        fs::write(dir.join("php"), crate::unix::optimize(&crate::stack::show_frames(&fs::read(build.join("sapi/cli/php"))?)?)?)?;
        for f in ["LICENSE", "README.REDIST.BINS", "php.ini-development", "php.ini-production"] { fs::copy(source.join(f), dir.join(f))?; }
        quiet(Command::new("cp").arg("-r").arg(libs.join("licenses")).arg(dir), dir)?;
        fs::remove_dir_all(&build)?;
        Ok(fs::remove_dir_all(&source)?)
    })
}
pub fn php() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    for (to, from) in [("/usr/bin/php", "php"), ("/usr/share/php/php.ini-development", "php.ini-development"), ("/usr/share/php/php.ini-production", "php.ini-production"),
        ("/usr/share/licenses/php/LICENSE", "LICENSE"), ("/usr/share/licenses/php/README.REDIST.BINS", "README.REDIST.BINS")] { f.push((to.into(), fs::read(dir.join(from))?)); }
    for d in ["bin", "lib", "include"] { crate::packages::add(&mut f, &dir.join("installed/usr").join(d), &format!("/usr/{d}"), &|_| true)?; }
    let here = root().display().to_string();
    if let Some((n, _)) = f.iter().find(|(n, d)| (n.starts_with("/usr/bin/php") || n.starts_with("/usr/include")) && n != "/usr/bin/php" && d.windows(here.len()).any(|w| w == here.as_bytes())) { return Err(format!("{n} names a folder of this computer").into()); }
    f.push(("/usr/bin/composer".into(), fs::read(download(COMPOSER.url, COMPOSER.sha256)?)?));
    crate::packages::add(&mut f, &dir.join("licenses"), "/usr/share/licenses/php", &|p| !p.ends_with("/libyaml.txt"))?;
    Ok((Manifest {
        name: "php".into(), version: "8.6.1".into(), title: "PHP".into(),
        description: "The PHP language for the command line, with its web server for development (`php -S`), Composer, and the extensions for databases (SQLite, MySQL), XML, curl, OpenSSL, mbstring, sockets, processes and archives. Extensions in C can be compiled in URE and loaded.".into(),
        license: "BSD-3-Clause AND MIT AND Apache-2.0 AND Zlib AND curl AND BSD-2-Clause".into(), homepage: "https://www.php.net".into(), ..Manifest::default()
    }, f))
}
