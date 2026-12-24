//! Perl, as its authors publish it, configured by perl-cross (which only takes part in building) and built for Linux (ADR 0032), with a true `fork` (ADR 0047).
use crate::{Res, packages::{Files, Source, add}, python::quiet, root, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{fs, path::PathBuf, process::Command};

pub const PERL: Source = Source { url: "https://www.cpan.org/src/5.0/perl-5.44.0.tar.gz", sha256: "3b855066b92491cb40e86affb1ca57d1a388aa43e51b91c7806a32c2f65f96c3" };
const CROSS: Source = Source { url: "https://github.com/arsv/perl-cross/releases/download/1.6.5/perl-cross-1.6.5.tar.gz", sha256: "81130cd4b8c6d9eb2a1959f37d44391a46ad6a6794fc41fed5441f74e85e3dd0" };
/// What Perl's extension `re`, a second copy of its regular expressions for debugging, has in common with Perl itself. As a library
/// that is loaded they do not meet. Here both are in one program.
const TWICE: [&str; 7] = ["add_above_Latin1_folds", "get_ANYOFHbbm_contents", "get_ANYOFM_contents", "populate_anyof_bitmap_from_invlist", "reg_add_data", "release_RExC_state", "set_ANYOF_arg"];
const ENCODINGS: [&str; 8] = ["Byte", "CN", "EBCDIC", "JP", "KR", "Symbol", "TW", "Unicode"];
/// How the package says to compile: as `cc` in URE builds for Linux.
const CC: &str = "cc";

fn files() -> Res<PathBuf> {
    let (cc, libc, readelf) = (crate::musl::compiler()?, crate::musl::musl()?, root().join("tools/perl-readelf.sh"));
    kept("perl", &[PERL.sha256.as_bytes(), CROSS.sha256.as_bytes(), &contents(&libc)?, &fs::read(&readelf)?, include_bytes!("perl.rs"), crate::musl::LAST_STEPS.as_bytes()], |dir| {
        unpack(&CROSS, dir)?; unpack(&PERL, dir)?;
        let source = dir.join("perl-5.44.0");
        quiet(Command::new("cp").arg("-r").arg(dir.join("perl-cross-1.6.5/.")).arg(&source), dir)?;
        // They only test Perl's own interface for extensions.
        for d in ["ext/XS-APItest", "ext/XS-Typemap"] { fs::remove_dir_all(source.join(d))?; }
        let re = source.join("ext/re/Makefile.PL");
        let renamed: String = TWICE.iter().map(|n| format!(" -DPerl_{n}=re_{n}")).collect();
        let (text, theirs) = (fs::read_to_string(&re)?, "-DPERL_EXT_RE_BUILD");
        if text.matches(theirs).count() != 1 { return Err("Perl's extension `re` is built in another way than expected".into()); }
        fs::remove_file(&re)?; // It is read-only.
        fs::write(&re, text.replace(theirs, &format!("{theirs}{renamed}")))?;
        // A loop that makes no system calls hears of signals too.
        let perl = source.join("perl.h");
        let (text, theirs) = (fs::read_to_string(&perl)?, "#define PERL_ASYNC_CHECK() if");
        if text.matches(theirs).count() != 1 { return Err("Perl looks for signals in another way than expected".into()); }
        fs::remove_file(&perl)?;
        fs::write(&perl, text.replace(theirs, "#ifdef __wasm__\nvoid ure_poll_signals(void);\n#else\n#define ure_poll_signals() ((void)0) /* For the Perl that builds it, on this computer. */\n#endif\n#define PERL_ASYNC_CHECK() if (ure_poll_signals(), UNLIKELY(0)) {} else if"))?;
        // Where no true fork is possible, below the code of an extension, the child may not return from the function that calls `fork`. For
        // `system`, backticks and `open` it need not: they start programs from there.
        let system = source.join("iperlsys.h");
        let (text, theirs) = (fs::read_to_string(&system)?, "#  define PerlProc_fork()       my_fork()\n");
        if text.matches(theirs).count() != 1 { return Err("Perl calls fork in another way than expected".into()); }
        fs::remove_file(&system)?;
        fs::write(&system, text.replace(theirs, "#  define PerlProc_fork()       fork()\n"))?;
        // Only the code of extensions would be made, and their modules in Perl forgotten.
        let make = source.join("Makefile");
        let (text, theirs) = (fs::read_to_string(&make)?, "LINKTYPE=static static\n");
        if text.matches(theirs).count() != 1 { return Err("perl-cross builds extensions in another way than expected".into()); }
        fs::remove_file(&make)?;
        fs::write(&make, text.replace(theirs, "LINKTYPE=static static pm_to_blib\n"))?;
        // `L` is for long double. That glibc takes it for long long too is a habit of its own.
        let formats = source.join("cnf/configure_pfmt.sh");
        let mut text = fs::read_to_string(&formats)?;
        for c in ["d", "i", "o", "u", "x", "X"] { text = text.replace(&format!("'\"L{c}\"'"), &format!("'\"ll{c}\"'")); }
        fs::remove_file(&formats)?; fs::write(&formats, text)?;
        // Encodings are extensions within an extension, which a Perl that loads libraries would find.
        let mods = source.join("cnf/configure_mods.sh");
        let (text, theirs) = (fs::read_to_string(&mods)?, "msg \"Static modules: $static_ext\"\n");
        if text.matches(theirs).count() != 1 { return Err("perl-cross looks for extensions in another way than expected".into()); }
        fs::remove_file(&mods)?;
        fs::write(&mods, text.replace(theirs, &format!("for e in {}; do extadd xs cpan/Encode/$e; done\n{theirs}", ENCODINGS.join(" "))))?;
        let mut text = fs::read_to_string(&make)?;
        for e in ENCODINGS { text += &format!("\ncpan/Encode/{e}/Makefile: | cpan/Encode/Makefile\ncpan/Encode/{e}/pm_to_blib: | cpan/Encode/pm_to_blib\n"); }
        fs::write(&make, text)?;
        let cc = cc.display().to_string();
        quiet(Command::new("./configure").args(["--target=wasm32-linux-musl", "--mode=cross", "--prefix=/usr", "--all-static", "--host-cc=gcc", "--with-ar=llvm-ar", "--with-ranlib=llvm-ranlib", "--with-nm=llvm-nm", "--with-objdump=llvm-objdump"])
            .arg(format!("--with-cc={cc}")).arg(format!("--with-readelf={}", readelf.display())).env("HOSTCC", "gcc")
            // Perl's code reads the same memory as different types, and counts on numbers that wrap around: its own Configure says so to every compiler.
            // musl takes any name for a locale, and says them all in the order of its numbers.
            .args(["-Dprivlib=/usr/share/perl5", "-Darchlib=/usr/lib/perl5", "-Dsitelib=/usr/local/share/perl5", "-Dsitearch=/usr/local/lib/perl5", "-Doptimize=-O2", "-Dcccdlflags= ", "-Accflags=-D_GNU_SOURCE -fno-strict-aliasing -fwrapv",
                "-Dd_setlocale_accepts_any_locale_name", "-Ud_perl_lc_all_uses_name_value_pairs", "-Dd_perl_lc_all_separator", "-Dperl_lc_all_separator=\";\"",
                "-Dd_perl_lc_all_category_positions_init", "-Dperl_lc_all_category_positions_init={ LC_CTYPE, LC_NUMERIC, LC_TIME, LC_COLLATE, LC_MONETARY, LC_MESSAGES }",
                "-Uuselargefiles", "-Duse64bitint", "-Dbyteorder=12345678", "-Dosname=linux", "-Dosvers=6.18", "-Darchname=wasm32-linux"]), &source)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)), &source)?;
        quiet(Command::new("make").arg(format!("DESTDIR={}", dir.display())).arg("install"), &source)?;
        // What Perl knows of this computer, it shall know of URE instead.
        let lib = dir.join("usr/lib/perl5");
        for f in ["Config.pm", "Config_heavy.pl", "CORE/config.h"] {
            let text = fs::read_to_string(lib.join(f))?;
            let text: Vec<String> = text.lines().filter(|l| !l.starts_with("config_arg")).map(|l| {
                // Its own extensions are part of it (ADR 0055). Those from elsewhere are loaded.
                let l = l.replace("cccdlflags=' '", "cccdlflags='-fPIC'").replace("ccdlflags='-Wl,-E'", "ccdlflags='-rdynamic'");
                // As Perl's own Configure calls them.
                let l = if l.contains("extensions='") || l.starts_with("static_ext='") { l.replace("Scalar/List/Utils", "List/Util").replace("PathTools", "Cwd") } else { l };
                let l = l.replace(&cc, CC).replace(&readelf.display().to_string(), "readelf");
                if l.contains('=') { l.replace("='llvm-", "='") } else { l }
            }).collect();
            let text = text.join("\n") + "\n";
            if text.contains(&root().display().to_string()) { return Err(format!("{f} names a folder of this computer").into()); }
            fs::remove_file(lib.join(f))?; fs::write(lib.join(f), text)?;
        }
        for f in ["Copying", "Artistic"] { fs::copy(source.join(f), dir.join(f))?; }
        fs::remove_dir_all(dir.join("perl-cross-1.6.5"))?;
        Ok(fs::remove_dir_all(&source)?)
    })
}
pub fn perl() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    // The manual comes as perldoc reads it, not a second time as pages for `man`.
    for d in ["bin", "lib", "share/perl5"] { add(&mut f, &dir.join("usr").join(d), &format!("/usr/{d}"), &|p| !p.ends_with(".packlist"))?; }
    // cpan looks whether it may write there, and a package has no empty folders.
    for (d, what) in [("lib", "with parts in C"), ("share", "written in Perl")] { f.push((format!("/usr/local/{d}/perl5/README.txt"), format!("Modules from CPAN that are {what} are installed here.\n").into_bytes())); }
    for l in ["Copying", "Artistic"] { f.push((format!("/usr/share/licenses/perl/{l}"), fs::read(dir.join(l))?)); }
    Ok((Manifest {
        name: "perl".into(), version: "5.44.0".into(), title: "Perl".into(),
        description: "The Perl language with its standard modules, cpan, prove and perldoc. Modules from CPAN can be installed; their parts in C are compiled in URE.".into(),
        license: "GPL-1.0-or-later OR Artistic-1.0-Perl".into(), homepage: "https://www.perl.org".into(), ..Manifest::default()
    }, f))
}
