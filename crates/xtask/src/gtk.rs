//! GTK 3 for Linux programs, with the libraries that it stands on (ADR 0063): static, on the package `x11`.
use crate::{Res, packages::{Files, Source, add}, python::quiet, root, run, unix::{contents, kept}, x11::{self, Builder, INCLUDE, LIB}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

const GLIB: Source = Source { url: "https://download.gnome.org/sources/glib/2.88/glib-2.88.4.tar.xz", sha256: "25fd169f3b2f91fe2391ad297883ce0fcf30c69fc789ffd1c9672d1332b1c5a8" };
const GLIB_OPTIONS: [&str; 12] = ["-Dtests=false", "-Dintrospection=disabled", "-Dselinux=disabled", "-Dlibmount=disabled", "-Dnls=disabled", "-Dman-pages=disabled", "-Ddtrace=disabled", "-Dsystemtap=disabled", "-Dsysprof=disabled", "-Dxattr=false", "-Dglib_debug=disabled", "-Dlibelf=disabled"];
/// In the order in which they need each other: name, source, options of its own build.
const PARTS: [(&str, Source, &[&str]); 12] = [
    ("pcre2", crate::r::PCRE, &["--disable-jit", "--disable-pcre2grep-libz", "--disable-pcre2grep-libbz2"]),
    ("glib", GLIB, &GLIB_OPTIONS),
    ("fribidi", Source { url: "https://github.com/fribidi/fribidi/releases/download/v1.0.18/fribidi-1.0.18.tar.xz", sha256: "1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f" }, &["-Ddocs=false", "-Dtests=false", "-Dbin=false"]),
    ("harfbuzz", Source { url: "https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz", sha256: "e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb" },
        &["-Dtests=disabled", "-Ddocs=disabled", "-Dutilities=disabled", "-Dglib=enabled", "-Dgobject=disabled", "-Dcairo=disabled", "-Dicu=disabled", "-Dfreetype=enabled", "-Dintrospection=disabled"]),
    ("cairo", Source { url: "https://cairographics.org/releases/cairo-1.18.6.tar.xz", sha256: "1c767308174337a74694da0f3ec069c271452163a1ef4540964c50c301f157d4" },
        &["-Dtests=disabled", "-Dgtk_doc=false", "-Dglib=enabled", "-Dfontconfig=enabled", "-Dfreetype=enabled", "-Dxlib=enabled", "-Dxcb=enabled", "-Dzlib=enabled", "-Dpng=enabled", "-Dspectre=disabled", "-Dsymbol-lookup=disabled"]),
    ("pango", Source { url: "https://download.gnome.org/sources/pango/1.57/pango-1.57.1.tar.xz", sha256: "e65d6d117080dc3aeeb7d8b4b3b518f7383aa2e6cfce23117c623cd624764c2f" },
        &["-Dintrospection=disabled", "-Ddocumentation=false", "-Dbuild-testsuite=false", "-Dbuild-examples=false", "-Dfontconfig=enabled", "-Dfreetype=enabled", "-Dcairo=enabled", "-Dxft=disabled", "-Dlibthai=disabled"]),
    ("libjpeg-turbo", Source { url: "https://github.com/libjpeg-turbo/libjpeg-turbo/releases/download/3.2.2/libjpeg-turbo-3.2.2.tar.gz", sha256: "6d47c2b56790451c118a7a5d6a905c7a0f0ca51ba7adeaf5321f576d95ed385a" }, &["-DENABLE_SHARED=OFF", "-DWITH_SIMD=OFF", "-DWITH_TURBOJPEG=OFF", "-DWITH_TOOLS=OFF", "-DWITH_TESTS=OFF"]),
    ("gdk-pixbuf", Source { url: "https://download.gnome.org/sources/gdk-pixbuf/2.44/gdk-pixbuf-2.44.8.tar.xz", sha256: "919f529512961a12e81cd4b4b466a48c3933469e7f9a310c6513cd4fb252ba3c" },
        &["-Dbuiltin_loaders=all", "-Dpng=enabled", "-Djpeg=enabled", "-Dtiff=disabled", "-Dglycin=disabled", "-Dgio_sniffing=false", "-Dintrospection=disabled", "-Dtests=false", "-Dinstalled_tests=false", "-Dman=false", "-Dgtk_doc=false", "-Dthumbnailer=disabled"]),
    // Only for the check that ATK's build makes.
    (WITHOUT, crate::php::LIBXML, &["--without-python", "--without-modules", "--without-threads", "--without-programs"]),
    ("atk", Source { url: "https://download.gnome.org/sources/at-spi2-core/2.60/at-spi2-core-2.60.8.tar.xz", sha256: "734ff15eca318cdeac630315b92f04a6cf9baf60eee2e9fe771ae979546f76e5" }, &["-Datk_only=true", "-Dintrospection=disabled", "-Ddocs=false"]),
    // GTK's sources name its functions for OpenGL. The X server has none, so GTK draws with Cairo.
    ("epoxy", Source { url: "https://github.com/anholt/libepoxy/archive/refs/tags/1.5.10.tar.gz", sha256: "a7ced37f4102b745ac86d6a70a9da399cc139ff168ba6b8002b4d8d43c900c15" }, &["-Degl=no", "-Dglx=yes", "-Dx11=true", "-Dtests=false"]),
    ("gtk", Source { url: "https://download.gnome.org/sources/gtk/3.24/gtk-3.24.52.tar.xz", sha256: "80931fa472a77b9a164f6740e3c0b444fac6770054632d35a7ff9d679e5e7b9f" },
        &["-Dwayland_backend=false", "-Dwin32_backend=false", "-Dquartz_backend=false", "-Dintrospection=false", "-Dtests=false", "-Dexamples=false", "-Ddemos=true", "-Dcolord=no", "-Dprint_backends=file", "-Dbuiltin_immodules=all"]),
];
const WITHOUT: &str = "libxml2";
const NANOSVG: Source = Source { url: "https://github.com/memononen/nanosvg/archive/239e102ec2c691f2902e20ace2ed36ee4a35cfe6.tar.gz", sha256: "2bc68bdb518d7800252042e5cad50a0ab321596f0cbf49ef2a752926329063d2" };
const ADWAITA: Source = Source { url: "https://download.gnome.org/sources/adwaita-icon-theme/50/adwaita-icon-theme-50.0.tar.xz", sha256: "fac6e0401fca714780561a081b8f7e27c3bc1db34ebda4da175081f26b24d460" };
const HICOLOR: Source = Source { url: "https://icon-theme.freedesktop.org/releases/hicolor-icon-theme-0.18.tar.xz", sha256: "db0e50a80aa3bf64bb45cbca5cf9f75efd9348cf2ac690b907435238c3cf81d7" };
/// GLib's programs that builds run. The same source makes them for this computer.
const TOOLS: [&str; 5] = ["glib-mkenums", "glib-genmarshal", "glib-compile-resources", "glib-compile-schemas", "gdbus-codegen"];
/// What of the programs goes into the package.
const PROGRAMS: [&str; 8] = ["glib-mkenums", "glib-genmarshal", "glib-compile-resources", "glib-compile-schemas", "gdbus-codegen", "gdk-pixbuf-csource", "gtk-update-icon-cache", "gtk3-widget-factory"];

/// To be raised with every change of `prepare` or `built`, which build again then.
const STEPS: &[u8] = b"1";
/// Each of `changes` must fit exactly once: another version may need another change.
fn change(file: &Path, changes: &[(&str, &str)]) -> Res {
    let mut t = fs::read_to_string(file)?;
    for (from, to) in changes {
        if t.matches(from).count() != 1 { return Err(format!("{} does not have this once: {from}", file.display()).into()); }
        t = t.replacen(from, to, 1);
    }
    Ok(fs::write(file, t)?)
}
fn native() -> Res<PathBuf> {
    Ok(kept("glib-host", &[GLIB.sha256.as_bytes(), GLIB_OPTIONS.concat().as_bytes()], |dir| {
        let (meson, from) = (x11::meson(&dir.join("meson"))?, x11::unpack(GLIB.url, GLIB.sha256, &dir.join("src"))?);
        let build = from.join("building");
        // Its tools find their Python files from where they are.
        quiet(Command::new("python3").arg(&meson).args(["setup", "--buildtype=release", "--wrap-mode=nodownload", "-Ddefault_library=static", "--libdir=lib"]).arg(format!("--prefix={}", dir.join("usr").display())).args(GLIB_OPTIONS).arg(&build).arg(&from), &from)?;
        quiet(Command::new("ninja").arg("-C").arg(&build), &from)?;
        quiet(Command::new("python3").arg(&meson).args(["install", "-C"]).arg(&build), &from)?;
        for d in ["meson", "src"] { fs::remove_dir_all(dir.join(d))?; }
        Ok(())
    })?.join("usr/bin"))
}
fn files_below(dir: &Path) -> Res<std::collections::BTreeSet<String>> {
    let (mut found, mut todo) = (std::collections::BTreeSet::new(), vec![dir.to_path_buf()]);
    while let Some(d) = todo.pop() { for e in fs::read_dir(d)? { let e = e?; if e.file_type()?.is_dir() { todo.push(e.path()); } else { found.insert(format!("/{}", e.path().strip_prefix(dir)?.display())); } } }
    Ok(found)
}
/// What URE changes before a part is built.
fn prepare(b: &Builder, name: &str, from: &Path) -> Res {
    let own = root().join("sdk/gtk");
    match name {
        // Its children borrow the program's memory instead of getting a copy: a program that can be copied is twice as large.
        "glib" => run(Command::new("patch").args(["-p1", "--quiet", "-i"]).arg(own.join("glib.patch")).current_dir(from)),
        // A new warning of the compiler, which Pango's build takes for an error.
        "pango" => change(&from.join("meson.build"), &[("    '-Werror=unused-but-set-variable',\n", "")]),
        "gdk-pixbuf" => {
            let (svg, to) = (x11::unpack(NANOSVG.url, NANOSVG.sha256, &b.src("nanosvg"))?, from.join("gdk-pixbuf"));
            for f in ["nanosvg.h", "nanosvgrast.h"] { fs::copy(svg.join("src").join(f), to.join(f))?; }
            fs::copy(svg.join("LICENSE.txt"), b.at("/usr/share/licenses/gtk/nanosvg.txt"))?;
            fs::copy(own.join("io-svg.c"), to.join("io-svg.c"))?;
            change(&to.join("meson.build"), &[("\nloaders = {\n", "\nloaders = {\n  'svg': { 'sources': [ 'io-svg.c' ] },\n")])?;
            change(&to.join("gdk-pixbuf-io.c"), &[
                ("#ifdef INCLUDE_png\n        load_one_builtin_module (png);", "#ifdef INCLUDE_svg\n        load_one_builtin_module (svg);\n#endif\n#ifdef INCLUDE_png\n        load_one_builtin_module (png);"),
                ("#ifdef INCLUDE_png\n        try_module (png,png);", "#ifdef INCLUDE_svg\n        try_module (svg,svg);\n#endif\n#ifdef INCLUDE_png\n        try_module (png,png);"),
                ("module (png);\nmodule (jpeg);", "module (svg);\nmodule (png);\nmodule (jpeg);")])
        }
        "gtk" => {
            let (o, bridge) = (b.dir.join("atk-bridge.o"), b.at(INCLUDE).join("at-spi2-atk/2.0"));
            run(Command::new(&b.cc).args(["-O2", "-c"]).arg(own.join("atk-bridge.c")).arg("-o").arg(&o))?;
            run(Command::new("llvm-ar").arg("rcs").arg(b.at(LIB).join("libatk-bridge-2.0.a")).arg(&o))?;
            fs::create_dir_all(&bridge)?;
            fs::copy(own.join("atk-bridge.h"), bridge.join("atk-bridge.h"))?;
            fs::write(b.at(LIB).join("pkgconfig/atk-bridge-2.0.pc"), format!("prefix=/usr\nlibdir={LIB}\nincludedir={INCLUDE}\n\nName: atk-bridge-2.0\nDescription: Stands in for the way to screen readers, which URE does not have\nVersion: 2.60.8\nRequires: atk\nLibs: -L${{libdir}} -latk-bridge-2.0\nCflags: -I${{includedir}}/at-spi2-atk/2.0\n"))?;
            // A program is one file here, and loads no parts of GTK.
            let backends = from.join("modules/printbackends/meson.build");
            let t = fs::read_to_string(&backends)?;
            Ok(fs::write(backends, t.replace("shared_module(", "static_library("))?)
        }
        _ => Ok(()),
    }
}
/// Everything, with the libraries of X11, below `out/`; `new` lists what those did not have.
fn built() -> Res<PathBuf> {
    let (libraries, tools) = (x11::libraries()?, native()?);
    let parts: String = PARTS.iter().map(|(n, s, o)| format!("{n}{}{o:?}", s.sha256)).collect();
    kept("gtk", &[libraries.as_os_str().as_encoded_bytes(), tools.as_os_str().as_encoded_bytes(), parts.as_bytes(), NANOSVG.sha256.as_bytes(), &contents(&root().join("sdk/gtk"))?, &fs::read(crate::musl::compiler_cxx()?)?, STEPS, crate::musl::LAST_STEPS.as_bytes()], |dir| {
        run(Command::new("cp").arg("-r").arg(libraries.join("out")).arg(dir))?;
        let before = files_below(&libraries.join("out"))?;
        let b = Builder::new(dir, "gtk")?;
        // Meson looks for them in both files, depending on who asks.
        let ours = format!("[binaries]\n{}", TOOLS.map(|t| format!("{t} = '{}'\n", tools.join(t).display())).concat());
        change(&dir.join("cross.ini"), &[("[binaries]\n", &ours)])?;
        fs::write(dir.join("native.ini"), ours)?;
        crate::musl::own_ffi(&b.at(INCLUDE), &b.at(LIB))?;
        for (name, source, options) in &PARTS {
            let from = x11::unpack(source.url, source.sha256, &b.src(name))?;
            prepare(&b, name, &from)?;
            b.build(name, &from, options)?;
        }
        let new: Vec<String> = files_below(&b.out)?.into_iter().filter(|p| !before.contains(p)).collect();
        fs::write(dir.join("new"), new.join("\n"))?;
        Ok(fs::remove_dir_all(dir.join("src"))?)
    })
}
/// A shared library brings those that it needs by itself, so these files name them apart, for static programs only. All are static here.
fn all_public(pc: &str) -> String { pc.replace("Requires.private:", "Requires:").replace("Libs.private:", "Libs:") }
/// pkgconf takes only the last of several lines with the same name.
fn one_line_each(pc: &str) -> String {
    let mut out: Vec<String> = vec![];
    for l in pc.lines() {
        let field = ["Requires:", "Libs:"].into_iter().find(|f| l.starts_with(f));
        match field.and_then(|f| Some((f, out.iter_mut().find(|o| o.starts_with(f))?))) { Some((f, o)) => { let more = l[f.len()..].trim(); o.truncate(o.trim_end().len()); o.push_str(if f == "Libs:" { " " } else { ", " }); o.push_str(more); } None => out.push(l.into()) }
    }
    out.join("\n") + "\n"
}
fn wanted(p: &str) -> bool {
    if let Some(name) = p.strip_prefix("/usr/bin/") { return PROGRAMS.contains(&name); }
    // Settings of single input methods, which have the same ones inside.
    !["/etc/", "/usr/share/man/", "/usr/share/doc/", "/usr/share/gtk-doc/", "/usr/share/locale/", "/usr/share/gdb/", "/usr/share/gettext/", "/usr/share/bash-completion/", "/usr/share/glib-2.0/valgrind/", "/usr/share/glib-2.0/gettext/", "/usr/libexec/", "/usr/lib/python"].iter().any(|u| p.starts_with(u))
        // The package `clang` has libffi. The other one is not needed after the build.
        && !["libffi", "/ffi.h", "libxml", "/xmlversion", "/gtk-3.0/3.0.0/", "/cmake/", "/gtk3-demo", "org.gtk.Demo"].iter().any(|n| p.contains(n)) && !p.ends_with(".la")
}
fn theme(f: &mut Files, source: &Source, name: &str, licence: &str) -> Res {
    let from = crate::packages::only_entry(&crate::packages::fetch(source)?)?;
    let to = format!("/usr/share/icons/{name}");
    f.push((format!("{to}/index.theme"), fs::read(from.join("index.theme"))?));
    let icons = from.join(name);
    if icons.exists() {
        let first = f.len();
        // The desktop has pointers of its own.
        add(f, &icons, &to, &|p| !p.starts_with("cursors/"))?;
        let cache = crate::icons::cache(f[first..].iter().map(|(p, _)| &p[to.len() + 1..]));
        f.push((format!("{to}/icon-theme.cache"), cache));
    }
    for e in fs::read_dir(&from)? { let e = e?; let n = e.file_name().to_string_lossy().into_owned(); if n.starts_with("COPYING") { f.push((format!("/usr/share/licenses/gtk/{licence}-{n}.txt"), fs::read(e.path())?)); } }
    Ok(())
}
pub fn package() -> Res<(Manifest, Files)> {
    let dir = built()?;
    let new = fs::read_to_string(dir.join("new"))?;
    let mut f = Files::new();
    for p in new.lines().filter(|p| wanted(p)) {
        let mut b = fs::read(dir.join("out").join(p.trim_start_matches('/')))?;
        if p.ends_with(".pc") { b = one_line_each(&all_public(&String::from_utf8(b).map_err(|_| format!("{p} is no text"))?)).into_bytes(); }
        f.push((p.into(), b));
    }
    theme(&mut f, &ADWAITA, "Adwaita", "adwaita")?;
    theme(&mut f, &HICOLOR, "hicolor", "hicolor")?;
    // Programs ask for their settings in this one file.
    let schemas = dir.join("schemas");
    fs::remove_dir_all(&schemas).ok();
    fs::create_dir(&schemas)?;
    for (p, b) in f.iter().filter(|(p, _)| p.starts_with("/usr/share/glib-2.0/schemas/")) { fs::write(schemas.join(p.rsplit('/').next().unwrap_or(p)), b)?; }
    run(Command::new(native()?.join("glib-compile-schemas")).arg(&schemas))?;
    f.push(("/usr/share/glib-2.0/schemas/gschemas.compiled".into(), fs::read(schemas.join("gschemas.compiled"))?));
    for n in ["glib.patch", "io-svg.c", "atk-bridge.c", "atk-bridge.h"] { f.push((format!("/usr/share/licenses/gtk/changes/{n}"), fs::read(root().join("sdk/gtk").join(n))?)); }
    f.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((Manifest {
        name: "gtk".into(), version: "3.24.52".into(), title: "GTK 3".into(),
        description: "The toolkit of many Linux programs with windows, with GLib, Pango, Cairo, HarfBuzz and gdk-pixbuf, for programs built from source: cc program.c $(pkg-config --cflags --libs gtk+-3.0). With Adwaita's icons and gtk3-widget-factory, which shows what there is. Its windows need the package x11, and its tools the package python.".into(),
        license: "LGPL-2.1-or-later AND LGPL-2.0-or-later AND (LGPL-2.1-only OR MPL-1.1) AND MIT AND BSD-3-Clause AND IJG AND Zlib AND (LGPL-3.0-only OR CC-BY-SA-3.0) AND GPL-2.0-only".into(), homepage: "https://www.gtk.org".into(), ..Manifest::default()
    }, f))
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_what_a_static_program_needs() {
        let pc = "Name: a\nRequires: b >= 1 c\nRequires.private: d\nLibs: -la\nLibs.private: -lm\nCflags: -I/x\n";
        assert_eq!(super::one_line_each(&super::all_public(pc)), "Name: a\nRequires: b >= 1 c, d\nLibs: -la -lm\nCflags: -I/x\n");
        assert_eq!(super::one_line_each(&super::all_public("Name: a\nLibs.private: -lm\n")), "Name: a\nLibs: -lm\n");
    }
    #[test]
    fn leaves_out_what_others_have() {
        assert!(super::wanted("/usr/bin/glib-mkenums") && super::wanted("/usr/include/wasm32-linux-musl/gtk-3.0/gtk/gtk.h"));
        for p in ["/usr/bin/gio", "/usr/lib/wasm32-linux-musl/libxml2.a", "/usr/lib/wasm32-linux-musl/libffi.a", "/usr/share/locale/de/LC_MESSAGES/gtk30.mo"] { assert!(!super::wanted(p), "{p}"); }
    }
}
