//! X11 for Linux programs (ADR 0044): X.Org's server with URE's desktop as its screen, the libraries, and a few of its programs.
use crate::{Res, packages::{Files, Source, add, download}, python::quiet, root, run, unix::{contents, kept}};
use pkg::Manifest;
use std::{fs, path::{Path, PathBuf}, process::Command};

/// In the order in which they need each other: the folder on x.org or the whole address, name and version, hash, options.
const PARTS: [(&str, &str, &str, &[&str]); 39] = [
    ("proto", "xorgproto-2026.1", "f9bfe4a9ed8c8ab9d2a3b0d49797f046052dadd06b7a8b45dbffaffb137e8290", &[]),
    ("lib", "xtrans-1.6.0", "faafea166bf2451a173d9d593352940ec6404145c5d1da5c213423ce4d359e92", &[]),
    ("lib", "libXau-1.0.12", "74d0e4dfa3d39ad8939e99bda37f5967aba528211076828464d2777d477fc0fb", &[]),
    ("lib", "libXdmcp-1.1.5", "d8a5222828c3adab70adf69a5583f1d32eb5ece04304f7f8392b6a353aa2228c", &[]),
    ("xcb", "xcb-proto-1.17.0", "2c1bacd2110f4799f74de6ebb714b94cf6f80fb112316b1219480fd22562148c", &[]),
    ("xcb", "libxcb-1.17.0", "599ebf9996710fea71622e6e184f3a8ad5b43d0e5fa8c4e407123c88a59a6d55", &[]),
    ("lib", "libX11-1.8.14", "bbc78c46217174655c2b32b138ad119f3ac15f50808b4d0b3a2677a4b1afc950", &["--disable-loadable-i18n", "--disable-loadable-xcursor", "--disable-composecache", "--with-keysymdefdir=KEYSYMS"]),
    ("lib", "libXext-1.3.7", "6c643c7035cdacf67afd68f25d01b90ef889d546c9fcd7c0adf7c2cf91e3a32d", &[]),
    ("lib", "libXrender-0.9.13", "3fe88c609df6782e1e7af2e4de36b2563d70cd70ff7dcb1cda561ad64912bb64", &[]),
    ("lib", "libXfixes-6.0.2", "39f115d72d9c5f8111e4684164d3d68cc1fd21f9b27ff2401b08fddfc0f409ba", &[]),
    ("lib", "libXi-1.8.4", "ddd6057b89a91903bc2f884d55c8467440906945e482c36547260dff28661afc", &[]),
    ("lib", "libXrandr-1.5.5", "72b922c2e765434e9e9f0960148070bd4504b288263e2868a4ccce1b7cf2767a", &[]),
    ("lib", "libXcursor-1.2.3", "fde9402dd4cfe79da71e2d96bb980afc5e6ff4f8a7d74c159e1966afb2b2c2c0", &[]),
    ("lib", "libXinerama-1.1.6", "d00fc1599c303dc5cbc122b8068bdc7405d6fcb19060f4597fc51bd3a8be51d7", &[]),
    ("lib", "libXdamage-1.1.7", "127067f521d3ee467b97bcb145aeba1078e2454d448e8748eb984d5b397bde24", &[]),
    ("lib", "libXcomposite-0.4.7", "8bdf310967f484503fa51714cf97bff0723d9b673e0eecbf92b3f97c060c8ccb", &[]),
    ("lib", "libXtst-1.2.6", "f94f0b37c07d80d877f3eda2c2405cc7e62aa9842f6310354aa349e3d66a4fe5", &[]),
    ("lib", "libXScrnSaver-1.2.5", "5057365f847253e0e275871441e10ff7846c8322a5d88e1e187d326de1cd8d00", &[]),
    ("lib", "libxkbfile-1.2.0", "7f71884e5faf56fb0e823f3848599cf9b5a9afce51c90982baeb64f635233ebf", &[]),
    ("lib", "libfontenc-1.1.10", "daa186a49e3cc2b6fc585ca09971351e6f010f618abc6a164eda82e42e4aa4d6", &[]),
    ("lib", "libXfont2-2.0.10", "cef1f4ad9cd69f439bb1ac484bdc8f9d7f8e70215b92d8ca86b96e31513e5f9c", &["--disable-freetype", "--disable-fc"]),
    ("lib", "pixman-0.46.4", "a098c33924754ad43f981b740f6d576c70f9ed1006e12221b1845431ebce1239", &["-Dtests=disabled", "-Ddemos=disabled", "-Dgtk=disabled", "-Dlibpng=disabled", "-Dopenmp=disabled"]),
    ("lib", "libICE-1.1.2", "974e4ed414225eb3c716985df9709f4da8d22a67a2890066bc6dfc89ad298625", &[]),
    ("lib", "libSM-1.2.6", "be7c0abdb15cbfd29ac62573c1c82e877f9d4047ad15321e7ea97d1e43d835be", &["--without-libuuid"]),
    ("lib", "libXt-1.3.1", "e0a774b33324f4d4c05b199ea45050f87206586d81655f8bef4dba434d931288", &["--with-appdefaultdir=/usr/share/X11/app-defaults"]),
    ("lib", "libXmu-1.3.1", "81a99e94c4501e81c427cbaa4a11748b584933e94b7a156830c3621256857bc4", &[]),
    ("lib", "libXpm-3.5.20", "c064ead03e4dde78afdeb121fe0b644d25c550444cf903fbdc537f1a78f3ef74", &[]),
    ("lib", "libXaw-1.0.16", "731d572b54c708f81e197a6afa8016918e2e06dfd3025e066ca642a5b8c39c8f", &["--disable-xaw6"]),
    // Smooth text, as newer programs draw it.
    ("https://github.com/libexpat/libexpat/releases/download/R_2_11_0/expat-2.11.0.tar.xz", "expat-2.11.0", "61e7614b602201c28a189dafee78f5bceaee192bbde46a930752ff09cf5542fa", &["--without-docbook", "--without-examples", "--without-tests", "--without-xmlwf"]),
    ("https://github.com/pnggroup/libpng/archive/refs/tags/v1.6.59.tar.gz", "libpng-1.6.59", "2540302a1844ad2b2b501977abecfa850f265f97b78f065a712ab4074a89f5b5", &["--disable-tools", "--disable-tests"]),
    ("https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz", "freetype-2.15.0", "93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5", &["--with-zlib=yes", "--with-png=yes", "--with-bzip2=no", "--with-brotli=no", "--with-harfbuzz=no"]),
    // Packages cannot write in /etc.
    ("https://gitlab.freedesktop.org/api/v4/projects/890/packages/generic/fontconfig/2.18.4/fontconfig-2.18.4.tar.xz", "fontconfig-2.18.4", "95013637eff5f81d4871dd16cd098c273264c16d0f9f0b27cc43b81b2794bee3",
        &["-Ddoc=disabled", "-Dtests=disabled", "-Dcache-build=disabled", "-Dnls=disabled", "-Dxml-backend=expat", "-Dbaseconfig-dir=/usr/share/fontconfig", "-Dcache-dir=/var/cache/fontconfig", "-Ddefault-fonts-dirs=/usr/share/fonts", "-Dadditional-fonts-dirs=/home/user/.fonts"]),
    ("lib", "libXft-2.3.9", "60a25b78945ed6932635b3bb1899a517d31df7456e69867ffba27f89ff3976f5", &[]),
    ("app", "xkbcomp-1.5.0", "2ac31f26600776db6d9cd79b3fcd272263faebac7eb85fb2f33c7141b8486060", &[]),
    ("app", "xeyes-1.3.1", "5608d76b7b1aac5ed7f22f1b6b5ad74ef98c8693220f32b4b87dccee4a956eaa", &[]),
    ("app", "xclock-1.2.1", "e326cac20f7ad2af5412b9c4b70b1c3d392e08cd3cc6246e0a77b7c3935a4851", &["--without-xft", "--with-appdefaultdir=/usr/share/X11/app-defaults"]),
    ("app", "xcalc-1.1.3", "86e157b6174678675a4a912995dccd0ff4e2ce32b01bdd6f91bfe93333324980", &["--with-appdefaultdir=/usr/share/X11/app-defaults"]),
    ("app", "xev-1.2.7", "95167895924de58e34b1013b2b0c8476e90d0888c6c39e7ae9bc35e3a19dba04", &[]),
    ("app", "xdpyinfo-1.4.0", "dc1de6e6e091ed46c4837b0ae9811e8182f7be0d2af638cab3e530ff081a48b6", &[]),
];
/// What each library needs besides Linux's own ones.
const NEEDS: [(&str, &str); 21] = [("png16", "z"), ("freetype", "png16 z"), ("fontconfig", "freetype expat png16 z"), ("Xft", "fontconfig freetype expat png16 z Xrender X11 xcb Xau Xdmcp"),
    ("xcb", "Xau Xdmcp"), ("X11", "xcb Xau Xdmcp"), ("Xext", "X11 xcb Xau Xdmcp"), ("Xrender", "X11 xcb Xau Xdmcp"), ("Xfixes", "X11 xcb Xau Xdmcp"), ("Xi", "Xext X11 xcb Xau Xdmcp"), ("Xrandr", "Xext Xrender X11 xcb Xau Xdmcp"),
    ("Xcursor", "Xrender Xfixes X11 xcb Xau Xdmcp"), ("Xinerama", "Xext X11 xcb Xau Xdmcp"), ("Xdamage", "Xfixes X11 xcb Xau Xdmcp"), ("Xtst", "Xi Xext X11 xcb Xau Xdmcp"), ("Xss", "Xext X11 xcb Xau Xdmcp"), ("SM", "ICE"), ("Xpm", "X11 xcb Xau Xdmcp"),
    ("Xt", "SM ICE X11 xcb Xau Xdmcp"), ("Xmu", "Xt SM ICE Xext X11 xcb Xau Xdmcp"), ("Xaw7", "Xmu Xt Xpm SM ICE Xext X11 xcb Xau Xdmcp")];
const SERVER: (&str, &str) = ("xorg-server-26.1.0", "c6733ccc95bef576112c8df23ad76284352e339fefbdf60758376522db835f1c");
const KEYBOARDS: (&str, &str) = ("xkeyboard-config-2.48", "b77041324f0109f77161ee43743fe04baa485866af8460d31e476ad3f7648fd5");
const MESON: Source = Source { url: "https://github.com/mesonbuild/meson/releases/download/1.13.1/meson-1.13.1.tar.gz", sha256: "5d9174368bcbd90902a8283311ac28f8d8a4aca7e0a01a8da4d547917add3cf2" };
/// DejaVu's fonts, which programs get for "sans", "serif" and "monospace".
const DEJAVU: Source = Source { url: "https://github.com/dejavu-fonts/dejavu-fonts/releases/download/version_2_37/dejavu-fonts-ttf-2.37.tar.bz2", sha256: "fa9ca4d13871dd122f61258a80d01751d603b4d3ee14095d65453b4e846e17d7" };
const SDL: Source = Source { url: "https://github.com/libsdl-org/SDL/releases/download/release-3.4.22/SDL3-3.4.22.tar.gz", sha256: "60311d7eb782ba4db8dcf29c01c25e04071973a464a31dd96016dcdbe3ec9427" };
const FLTK: Source = Source { url: "https://github.com/fltk/fltk/archive/refs/tags/release-1.4.5.tar.gz", sha256: "7715e69ce081fa9ce6da48bb0dd3b07a4cf2cf937813814c04272f36fff593ea" };
const SITE: &str = "https://www.x.org/releases/individual";
pub(crate) const INCLUDE: &str = "/usr/include/wasm32-linux-musl";
pub(crate) const LIB: &str = "/usr/lib/wasm32-linux-musl";
/// The keyboard with which the server starts. It learns the user's own from what the browser says of the keys.
const KEYBOARD: &str = "xkb_keymap { xkb_keycodes { include \"evdev+aliases(qwerty)\" }; xkb_types { include \"complete\" }; xkb_compat { include \"complete\" }; xkb_symbols { include \"pc+us+inet(evdev)\" }; };";

pub(crate) fn unpack(url: &str, sha256: &str, to: &Path) -> Res<PathBuf> {
    fs::create_dir_all(to)?;
    run(Command::new("tar").arg("xf").arg(download(url, sha256)?).args(["--strip-components=1", "-C"]).arg(to))?;
    Ok(to.into())
}
/// Some have a file for each protocol.
fn licence(from: &Path, to: &Path) -> Res {
    let mut files: Vec<_> = fs::read_dir(from)?.collect::<Result<Vec<_>, _>>()?.into_iter().map(|f| f.path()).filter(|f| f.is_file() && f.file_name().is_some_and(|n| ["COPYING", "LICENSE", "LICENCE", "Copyright"].iter().any(|l| n.to_string_lossy().starts_with(l)))).collect();
    if files.is_empty() { return Err(format!("{} has no licence", from.display()).into()); }
    files.sort();
    Ok(fs::write(to, files.iter().map(fs::read).collect::<Result<Vec<_>, _>>()?.join(&b"\n"[..]))?)
}
/// Meson, whose program is one file of Python in there.
pub(crate) fn meson(to: &Path) -> Res<PathBuf> { Ok(unpack(MESON.url, MESON.sha256, to)?.join("meson.py")) }
/// Compiles parts of X.Org for Linux programs, and collects them below `out` as they lie in URE.
pub(crate) struct Builder { pub cc: PathBuf, pub dir: PathBuf, pub out: PathBuf, /** The package that it is for. */ package: String }
impl Builder {
    pub fn new(dir: &Path, package: &str) -> Res<Builder> {
        let b = Builder { cc: crate::musl::compiler()?, dir: dir.into(), out: dir.join("out"), package: package.into() };
        for d in [INCLUDE, LIB, &format!("/usr/share/licenses/{package}")] { fs::create_dir_all(b.at(d))?; }
        meson(&b.src("meson"))?;
        fs::write(dir.join("cross.ini"), format!("[binaries]\nc = '{}'\ncpp = '{}'\nar = 'llvm-ar'\nranlib = 'llvm-ranlib'\nnm = 'llvm-nm'\nstrip = 'llvm-strip'\npkg-config = 'pkg-config'\n[properties]\npkg_config_libdir = '{}'\nsys_root = '{}'\nneeds_exe_wrapper = true\n\
            [built-in options]\nc_args = ['-I{include}']\ncpp_args = ['-I{include}']\nc_link_args = ['-L{lib}']\ncpp_link_args = ['-L{lib}']\n[host_machine]\nsystem = 'linux'\ncpu_family = 'wasm32'\ncpu = 'wasm32'\nendian = 'little'\n", b.cc.display(), crate::musl::compiler_cxx()?.display(), b.modules(), b.out.display(), include = b.at(INCLUDE).display(), lib = b.at(LIB).display()))?;
        Ok(b)
    }
    pub fn at(&self, p: &str) -> PathBuf { self.out.join(p.trim_start_matches('/')) }
    pub fn src(&self, name: &str) -> PathBuf { self.dir.join("src").join(name) }
    fn modules(&self) -> String { format!("{}:{}", self.at(LIB).join("pkgconfig").display(), self.at("/usr/share/pkgconfig").display()) }
    fn licence(&self, name: &str, from: &Path) -> Res { licence(from, &self.at(&format!("/usr/share/licenses/{}/{name}.txt", self.package))) }
    /// Without targets, all of it is built and collected.
    fn meson(&self, from: &Path, options: &[&str], targets: &[&str]) -> Res<PathBuf> {
        let (build, meson) = (from.join("building"), self.src("meson").join("meson.py"));
        // fontconfig needs gperf.
        let path = format!("{}:{}", crate::host::gperf()?.display(), std::env::var("PATH")?);
        // Programs for this computer that the build runs.
        let own = Some(self.dir.join("native.ini")).filter(|f| f.exists()).map(|f| format!("--native-file={}", f.display()));
        quiet(Command::new("python3").arg(&meson).args(["setup", "--prefix=/usr", "--buildtype=release", "--wrap-mode=nodownload", "-Ddefault_library=static", "-Dprefer_static=true"]).args([format!("--libdir={LIB}"), format!("--includedir={INCLUDE}")])
            .arg("--cross-file").arg(self.dir.join("cross.ini")).args(own).args(options).env("PATH", &path).arg(&build).arg(from), from)?;
        quiet(Command::new("ninja").arg("-C").arg(&build).args(targets).env("PATH", &path), from)?;
        if targets.is_empty() { quiet(Command::new("python3").arg(&meson).args(["install", "-C"]).arg(&build).env("DESTDIR", &self.out), from)?; }
        Ok(build)
    }
    fn part(&self, (folder, name, sha256, options): &(&str, &str, &str, &[&str])) -> Res {
        let from = unpack(&if folder.starts_with("https:") { folder.to_string() } else { format!("{SITE}/{folder}/{name}.tar.xz") }, sha256, &self.src(name))?;
        self.build(name, &from, options)
    }
    /// Builds a part in the way that it has. Some have two: the options tell which is meant.
    pub fn build(&self, name: &str, from: &Path, options: &[&str]) -> Res {
        self.licence(name, from)?;
        if !from.join("configure").exists() && !from.join("meson.build").exists() { return self.cmake(from, options, &self.out); }
        if !from.join("configure").exists() || options.iter().any(|o| o.starts_with("-D")) { self.meson(from, options, &[])?; return Ok(()); }
        let build = from.join("building");
        fs::create_dir(&build)?;
        let path = std::env::var("PATH")?;
        let keysyms = self.at(INCLUDE).join("X11").display().to_string();
        quiet(Command::new(from.join("configure")).args(["--host=wasm32-unknown-linux-musl", "--build=x86_64-pc-linux-gnu", "--prefix=/usr", "--enable-static", "--disable-shared", "--disable-specs", "--disable-docs", "--disable-devel-docs", "--disable-unit-tests", "--without-xmlto", "--without-fop", "--disable-malloc0returnsnull"])
            .args([format!("--libdir={LIB}"), format!("--includedir={INCLUDE}")]).args(options.iter().map(|o| o.replace("KEYSYMS", &keysyms)))
            .env("CC", &self.cc).env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").env("NM", "llvm-nm").env("STRIP", "llvm-strip").env("CC_FOR_BUILD", "gcc")
            .env("PKG_CONFIG", "pkg-config --static").env("PKG_CONFIG_LIBDIR", self.modules()).env("PKG_CONFIG_SYSROOT_DIR", &self.out).env_remove("PKG_CONFIG_PATH")
            .env("PATH", &path)
            // Shared libraries contain these too.
            .env("CFLAGS", format!("-O2 -fPIC -I{}", self.at(INCLUDE).display())).env("CPPFLAGS", format!("-I{}", self.at(INCLUDE).display())).env("LDFLAGS", format!("-L{}", self.at(LIB).display())), &build)?;
        quiet(Command::new("make").arg(format!("-j{}", std::thread::available_parallelism()?)).env("PATH", &path), &build)?;
        quiet(Command::new("make").args(["install", &format!("DESTDIR={}", self.out.display())]).env("PATH", &path), &build)?;
        // Libtool's notes name folders of this computer.
        for f in fs::read_dir(self.at(LIB))? { let f = f?.path(); if f.extension().is_some_and(|e| e == "la") { fs::remove_file(f)?; } }
        Ok(())
    }
    /// Puts a library and those that it needs into one beside it.
    fn join(&self, whole: &Path, needs: &str, extension: &str) -> Res {
        let (joined, file) = (whole.with_extension(extension), self.dir.join("join.mri"));
        let libraries: String = [whole.to_path_buf()].into_iter().chain(needs.split(' ').map(|n| self.at(LIB).join(format!("lib{n}.a")))).map(|p| format!("addlib {}\n", p.display())).collect();
        fs::write(&file, format!("create {}\n{libraries}save\nend\n", joined.display()))?;
        run(Command::new("llvm-ar").arg("-M").stdin(fs::File::open(&file)?))
    }
    /// Builds with CMake, and collects the result below `to`.
    fn cmake(&self, from: &Path, options: &[&str], to: &Path) -> Res {
        let (build, tools) = (from.join("building"), self.dir.join("tools.cmake"));
        let (root, include, lib) = (self.at("/usr"), self.at(INCLUDE), self.at(LIB));
        fs::write(&tools, format!("set(CMAKE_SYSTEM_NAME Linux)\nset(CMAKE_SYSTEM_PROCESSOR wasm32)\nset(CMAKE_C_COMPILER {})\nset(CMAKE_CXX_COMPILER {})\nset(CMAKE_LIBRARY_ARCHITECTURE wasm32-linux-musl)\nset(CMAKE_FIND_ROOT_PATH {})\nset(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)\n\
            set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)\nset(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)\nset(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)\nset(CMAKE_C_FLAGS_INIT -I{})\nset(CMAKE_CXX_FLAGS_INIT -I{})\nset(CMAKE_EXE_LINKER_FLAGS_INIT -L{})\n\
            find_program(CMAKE_AR llvm-ar)\nfind_program(CMAKE_RANLIB llvm-ranlib)\n", self.cc.display(), crate::musl::compiler_cxx()?.display(), root.display(), include.display(), include.display(), lib.display()))?;
        quiet(Command::new("cmake").args(["-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_POSITION_INDEPENDENT_CODE=ON", "-DCMAKE_INSTALL_PREFIX=/usr"]).args([format!("-DCMAKE_TOOLCHAIN_FILE={}", tools.display()), format!("-DCMAKE_INSTALL_LIBDIR={LIB}"), format!("-DCMAKE_INSTALL_INCLUDEDIR={INCLUDE}")]).args(options)
            .env("PKG_CONFIG_LIBDIR", self.modules()).env("PKG_CONFIG_SYSROOT_DIR", &self.out).env_remove("PKG_CONFIG_PATH").arg("-S").arg(from).arg("-B").arg(&build), from)?;
        quiet(Command::new("ninja").arg("-C").arg(&build), from)?;
        quiet(Command::new("ninja").arg("-C").arg(&build).arg("install").env("DESTDIR", to), from)
    }
}
/// The libraries. Building takes about four minutes.
pub(crate) fn libraries() -> Res<PathBuf> {
    let parts: String = PARTS.iter().filter(|p| p.0 != "app").map(|p| format!("{p:?}")).collect();
    kept("x11-libraries", &[parts.as_bytes(), format!("{NEEDS:?} 3").as_bytes(), &fs::read(crate::musl::compiler()?)?], |dir| {
        let b = Builder::new(dir, "x11")?;
        // For compressed fonts.
        let zlib = unpack(crate::python::ZLIB.url, crate::python::ZLIB.sha256, &b.src("zlib"))?;
        quiet(Command::new(zlib.join("configure")).env("CC", &b.cc).env("CFLAGS", "-O3 -fPIC").env("CHOST", "wasm32").env("AR", "llvm-ar").env("RANLIB", "llvm-ranlib").args(["--static", "--prefix=/usr", &format!("--libdir={LIB}"), &format!("--includedir={INCLUDE}")]), &zlib)?;
        quiet(Command::new("make").arg("libz.a"), &zlib)?;
        quiet(Command::new("make").args(["install", &format!("DESTDIR={}", b.out.display())]), &zlib)?;
        b.licence("zlib", &zlib)?;
        for p in PARTS.iter().filter(|p| p.0 != "app") { b.part(p)?; }
        // On Linux a shared library brings those that it needs. Here each contains them; the linker takes every function once.
        for (name, needs) in NEEDS { b.join(&b.at(LIB).join(format!("lib{name}.a")), needs, "whole")?; }
        for (name, _) in NEEDS { let whole = b.at(LIB).join(format!("lib{name}.a")); fs::rename(whole.with_extension("whole"), whole)?; }
        // The settings that are on are links to the available ones.
        let on = b.at("/usr/share/fontconfig/conf.d");
        for f in fs::read_dir(&on)? { let f = f?; if f.file_type()?.is_symlink() { let from = b.at("/usr/share/fontconfig/conf.avail").join(f.file_name()); fs::remove_file(f.path())?; fs::copy(from, f.path())?; } }
        Ok(fs::remove_dir_all(dir.join("src"))?)
    })
}
/// Everything, as it lies in URE, below `out/`.
fn built() -> Res<PathBuf> {
    let (libraries, sdk, window) = (libraries()?, root().join("sdk/x11"), root().join("sdk/c/ure.h"));
    kept("x11", &[libraries.as_os_str().as_encoded_bytes(), &contents(&sdk)?, &fs::read(&window)?, format!("{SERVER:?}{KEYBOARDS:?}{KEYBOARD}{MESON} 1", MESON = MESON.sha256).as_bytes(), PARTS.iter().filter(|p| p.0 == "app").map(|p| format!("{p:?}")).collect::<String>().as_bytes()], |dir| {
        run(Command::new("cp").arg("-r").arg(libraries.join("out")).arg(dir))?;
        let b = Builder::new(dir, "x11")?;
        for p in PARTS.iter().filter(|p| p.0 == "app") { b.part(p)?; }

        // The server knows glyphs by their SHA-1.
        let object = dir.join("sha1.o");
        run(Command::new(&b.cc).arg("-c").arg(sdk.join("sha1.c")).arg("-o").arg(&object))?;
        run(Command::new("llvm-ar").arg("rcs").arg(b.at(LIB).join("libsha1.a")).arg(&object))?;
        fs::copy(sdk.join("libsha1.h"), b.at(INCLUDE).join("libsha1.h"))?;
        fs::write(b.at(LIB).join("pkgconfig/libsha1.pc"), "Name: libsha1\nDescription: SHA-1\nVersion: 1\nLibs: -lsha1\n")?;
        let from = unpack(&format!("{SITE}/xserver/{}.tar.xz", SERVER.0), SERVER.1, &b.src("server"))?;
        run(Command::new("patch").args(["-p1", "--quiet", "-i"]).arg(sdk.join("server.patch")).current_dir(&from))?;
        for f in [&sdk.join("ure.c"), &window] { fs::copy(f, from.join("hw/ure").join(f.file_name().ok_or("no name")?))?; }
        let off = ["xorg", "xephyr", "xnest", "xvfb", "xwin", "xquartz", "glamor", "glx", "udev", "udev_kms", "pciaccess", "dri1", "dri2", "dri3", "drm", "xdmcp", "xdm-auth-1", "input_thread", "mitshm", "systemd_notify", "systemd_logind", "libunwind", "int10", "vgahw", "dga", "xselinux", "docs", "devel-docs"];
        let set = ["-Dure=true", "-Dsha1=libsha1", "-Dxkb_dir=/usr/share/X11/xkb", "-Dxkb_bin_dir=/usr/bin", "-Dxkb_output_dir=/tmp", "-Ddefault_font_path=built-ins,/usr/share/fonts/X11/misc,/usr/share/fonts/X11/75dpi", "-Dlog_dir=/tmp"];
        let off: Vec<String> = off.iter().map(|o| format!("-D{o}=false")).collect();
        let build = b.meson(&from, &off.iter().map(String::as_str).chain(set).collect::<Vec<_>>(), &["hw/ure/Xure"])?;
        fs::copy(build.join("hw/ure/Xure"), b.at("/usr/bin/Xure"))?;
        b.licence(SERVER.0, &from)?;
        for f in ["libsha1.a", "pkgconfig/libsha1.pc"] { fs::remove_file(b.at(LIB).join(f))?; }
        fs::remove_file(b.at(INCLUDE).join("libsha1.h"))?;

        let from = unpack(&format!("{SITE}/data/xkeyboard-config/{}.tar.xz", KEYBOARDS.0), KEYBOARDS.1, &b.src("keyboards"))?;
        b.meson(&from, &["-Dnls=false"], &[])?;
        b.licence(KEYBOARDS.0, &from)?;
        // A link to where they really are.
        let xkb = b.at("/usr/share/X11/xkb");
        fs::remove_file(&xkb)?;
        fs::rename(b.at("/usr/share/xkeyboard-config-2"), &xkb)?;
        let map = dir.join("keyboard.xkb");
        fs::write(&map, KEYBOARD)?;
        fs::create_dir(xkb.join("compiled"))?;
        run(Command::new("xkbcomp").args(["-w", "0", "-xkm"]).arg(format!("-I{}", xkb.display())).arg(&map).arg(xkb.join("compiled/pc_us_inet_evdev_.xkm")))?;
        Ok(fs::remove_dir_all(dir.join("src"))?)
    })
}
/// The fonts that older programs ask for by name, such as `8x13` or Helvetica. The server reads them as they are written (BDF).
const FONTS: [(&str, &str, &str); 3] = [("misc", "font-misc-misc-1.1.3", "79abe361f58bb21ade9f565898e486300ce1cc621d5285bec26e14b6a8618fed"),
    ("75dpi", "font-adobe-75dpi-1.0.4", "1281a62dbeded169e495cae1a5b487e1f336f2b4d971d92911c59c103999b911"), ("", "font-alias-1.0.5", "9f89e217bb73e0e3636a0a493fbf8b7c995156e0c53d9a0476d201b67c2d6b6e")];
fn fonts() -> Res<Files> {
    let mut f = Files::new();
    let source = |n: usize| crate::packages::only_entry(&crate::packages::fetch(&Source { url: Box::leak(format!("{SITE}/font/{}.tar.xz", FONTS[n].1).into_boxed_str()), sha256: FONTS[n].2 })?);
    let alias = source(2)?;
    f.push((format!("/usr/share/licenses/x11/{}.txt", FONTS[2].1), fs::read(alias.join("COPYING"))?));
    for (n, (folder, name, _)) in FONTS[..2].iter().enumerate() {
        let (from, to) = (source(n)?, format!("/usr/share/fonts/X11/{folder}"));
        let mut names: Vec<_> = fs::read_dir(&from)?.collect::<Result<Vec<_>, _>>()?.into_iter().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "bdf")).collect();
        names.sort();
        let mut list = vec![];
        for p in names {
            let (stem, text) = (p.file_stem().ok_or("no name")?.to_string_lossy().into_owned(), String::from_utf8_lossy(&fs::read(&p)?).into_owned());
            // Large ones for Japanese and Korean.
            if ["12x13ja", "18x18ja", "18x18ko", "k14"].contains(&&*stem) { continue; }
            // Most programs ask for the part of it that is Latin-1.
            for (file, font) in [(format!("{stem}.bdf.gz"), Some(text.clone())), (format!("{stem}-ISO8859-1.bdf.gz"), latin(&text))] {
                let Some(font) = font else { continue };
                list.push(format!("{file} {}\n", font.lines().find_map(|l| l.strip_prefix("FONT ")).ok_or("a font without a name")?));
                let mut z = flate2::GzBuilder::new().write(vec![], flate2::Compression::best());
                std::io::Write::write_all(&mut z, font.as_bytes())?;
                f.push((format!("{to}/{file}"), z.finish()?));
            }
        }
        f.push((format!("{to}/fonts.dir"), format!("{}\n{}", list.len(), list.concat()).into_bytes()));
        f.push((format!("{to}/fonts.alias"), fs::read(alias.join(folder).join("fonts.alias"))?));
        f.push((format!("/usr/share/licenses/x11/{name}.txt"), fs::read(from.join("COPYING"))?));
    }
    Ok(f)
}
/// The first 256 characters of a font in Unicode's order, which are those of ISO 8859-1.
fn latin(font: &str) -> Option<String> {
    let name = font.lines().find(|l| l.starts_with("FONT ") && l.to_ascii_uppercase().ends_with("-ISO10646-1"))?;
    let (head, glyphs) = font.split_once("\nCHARS ")?;
    let kept: Vec<&str> = glyphs.split("STARTCHAR ").skip(1).filter(|g| g.lines().find_map(|l| l.strip_prefix("ENCODING ")).and_then(|n| n.trim().parse::<i32>().ok()).is_some_and(|n| (0..256).contains(&n))).map(|g| g.trim_end().trim_end_matches("ENDFONT").trim_end()).collect();
    let head = head.replace(name, &format!("{}-ISO8859-1", &name[..name.len() - "-ISO10646-1".len()])).replace("CHARSET_REGISTRY \"ISO10646\"", "CHARSET_REGISTRY \"ISO8859\"");
    Some(format!("{head}\nCHARS {}\n{}ENDFONT\n", kept.len(), kept.iter().map(|g| format!("STARTCHAR {g}\n")).collect::<String>()))
}
pub fn x11() -> Res<(Manifest, Files)> {
    let out = built()?.join("out");
    let mut f = fonts()?;
    let unwanted = |p: &str| p.contains(".so") || ["usr/share/man/", "usr/share/doc/", "usr/share/aclocal/", "usr/share/xcb/", "usr/lib/python"].iter().any(|u| p.starts_with(u)) || p.starts_with("usr/bin/") && !["Xure", "xkbcomp", "xeyes", "xclock", "xcalc", "xev", "xdpyinfo", "fc-list", "fc-match"].contains(&&p[8..]);
    // Built in, in the package `zlib`.
    let elsewhere = |p: &str| ["/libz.a", "/zlib.pc", "/zlib.h", "/zconf.h"].iter().any(|n| p.ends_with(n));
    add(&mut f, &out, "", &|p| !unwanted(p) && !elsewhere(p))?;
    f.push((format!("{LIB}/libXaw.a"), fs::read(out.join(LIB.trim_start_matches('/')).join("libXaw7.a"))?));
    let dejavu = crate::packages::only_entry(&crate::packages::fetch(&DEJAVU)?)?;
    for font in ["Sans", "Sans-Bold", "Sans-Oblique", "SansMono", "SansMono-Bold", "Serif", "Serif-Bold"] { f.push((format!("/usr/share/fonts/dejavu/DejaVu{font}.ttf"), fs::read(dejavu.join(format!("ttf/DejaVu{font}.ttf")))?)); }
    f.push(("/usr/share/licenses/x11/dejavu.txt".into(), fs::read(dejavu.join("LICENSE"))?));
    for (name, title, comment) in [("xeyes", "Eyes", "Eyes that follow the pointer"), ("xclock", "X clock", "The time, by X.Org"), ("xcalc", "X calculator", "A calculator, by X.Org")] {
        f.push((format!("/usr/share/applications/{name}.desktop"), format!("[Desktop Entry]\nType=Application\nName={title}\nComment={comment}\nExec=/usr/bin/{name}\nCategories=Utility;\n").into_bytes()));
    }
    Ok((Manifest {
        name: "x11".into(), version: "26.1.0".into(), title: "X11 windows for Linux programs".into(),
        description: "X.Org's display server with URE's desktop as its screen, and the libraries with which Linux programs open windows: xcb, Xlib and its extensions, Xt, Xaw, Xft, FreeType, fontconfig, pixman. Starts by itself when a program needs it. With xeyes, xclock, xcalc, xev and xdpyinfo.".into(),
        license: "MIT AND ICU AND X11 AND HPND AND BSD-3-Clause AND Zlib AND FTL AND libpng-2.0 AND Bitstream-Vera".into(), homepage: "https://www.x.org".into(), ..Manifest::default()
    }, f))
}
/// A library for windows from one CMake project, with what it needs of X11 inside: what lies in URE, below `out/`.
fn toolkit(name: &str, source: &Source, options: &[&str], whole: &str, needs: &str) -> Res<PathBuf> {
    let libraries = libraries()?;
    let made = kept(name, &[libraries.as_os_str().as_encoded_bytes(), format!("{}{options:?}{whole}{needs} 1", source.sha256).as_bytes(), &fs::read(crate::musl::compiler_cxx()?)?], |dir| {
        let b = Builder { cc: crate::musl::compiler()?, dir: dir.into(), out: libraries.join("out"), package: name.into() };
        let (from, to) = (unpack(source.url, source.sha256, &b.src(name))?, dir.join("out"));
        b.cmake(&from, options, &to)?;
        let library = to.join(LIB.trim_start_matches('/')).join(format!("lib{whole}.a"));
        b.join(&library, needs, "whole")?;
        fs::rename(library.with_extension("whole"), &library)?;
        let licences = to.join("usr/share/licenses").join(name);
        fs::create_dir_all(&licences)?;
        licence(&from, &licences.join("LICENSE"))?;
        Ok(fs::remove_dir_all(dir.join("src"))?)
    })?;
    Ok(made.join("out"))
}
fn toolkit_files(out: &Path) -> Res<Files> {
    let mut f = Files::new();
    add(&mut f, out, "", &|p| !["usr/bin/", "usr/share/man/", "usr/share/doc/"].iter().any(|u| p.starts_with(u)) && !p.ends_with("_test.a"))?;
    // CMake writes down where it found the libraries that this one needs: in URE they lie in the same places, without the folder before.
    let built = libraries()?.join("out").display().to_string();
    for (p, b) in f.iter_mut().filter(|(p, _)| p.ends_with(".cmake") || p.ends_with(".pc")) {
        let t = String::from_utf8(std::mem::take(b)).map_err(|_| format!("{p} is no text"))?.replace(&built, "");
        if t.contains(&root().display().to_string()) { return Err(format!("{p} names a folder of this computer").into()); }
        *b = t.into_bytes();
    }
    Ok(f)
}
/// Games and other programs draw and play with it.
pub fn sdl() -> Res<(Manifest, Files)> {
    let off = ["SDL_SHARED", "SDL_X11_SHARED", "SDL_DEPS_SHARED", "SDL_X11_XSHM", "SDL_OPENGL", "SDL_OPENGLES", "SDL_VULKAN", "SDL_GPU", "SDL_CAMERA", "SDL_WAYLAND", "SDL_KMSDRM", "SDL_TESTS", "SDL_EXAMPLES", "SDL_TEST_LIBRARY"].map(|o| format!("-D{o}=OFF"));
    let out = toolkit("sdl", &SDL, &off.iter().map(String::as_str).chain(["-DSDL_STATIC=ON", "-DSDL_OSS=ON"]).collect::<Vec<_>>(), "SDL3", "Xcursor Xi Xfixes Xrandr Xss Xtst Xext Xrender X11 xcb Xau Xdmcp")?;
    Ok((Manifest { name: "sdl".into(), version: "3.4.22".into(), title: "SDL 3".into(), description: "The library with which many games draw, hear the keyboard and the pointer. For C and C++ programs built for Linux: cc --target=wasm32-linux-musl game.c -lSDL3. Its windows need the package x11.".into(), license: "Zlib".into(), homepage: "https://www.libsdl.org".into(), ..Manifest::default() }, toolkit_files(&out)?))
}
/// A small toolkit in C++: windows, buttons, menus.
pub fn fltk() -> Res<(Manifest, Files)> {
    let out = toolkit("fltk", &FLTK, &["-DFLTK_BUILD_TEST=OFF", "-DFLTK_BUILD_FLUID=OFF", "-DFLTK_BUILD_FLTK_OPTIONS=OFF", "-DFLTK_BUILD_GL=OFF", "-DFLTK_BACKEND_WAYLAND=OFF", "-DFLTK_USE_XFT=ON", "-DFLTK_BUILD_SHARED_LIBS=OFF", "-DFLTK_BUILD_FORMS=OFF"], "fltk", "Xft Xinerama Xcursor Xfixes Xrender Xext fontconfig freetype expat png16 z X11 xcb Xau Xdmcp")?;
    Ok((Manifest { name: "fltk".into(), version: "1.4.5".into(), title: "FLTK".into(), description: "A toolkit for windows with buttons, menus and text, in C++. For programs built for Linux: c++ --target=wasm32-linux-musl program.cc -lfltk. Its windows need the package x11.".into(), license: "LGPL-2.0-only WITH FLTK-exception".into(), homepage: "https://www.fltk.org".into(), ..Manifest::default() }, toolkit_files(&out)?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_font_for_latin_1_has_its_characters_only() {
        let glyph = |name: &str, n: i32| format!("STARTCHAR {name}\nENCODING {n}\nBITMAP\n00\nENDCHAR\n");
        let font = |set: &str, registry: &str, glyphs: &[String]| format!("STARTFONT 2.1\nFONT -a-b-{set}\nCHARSET_REGISTRY \"{registry}\"\nENDPROPERTIES\nCHARS {}\n{}ENDFONT\n", glyphs.len(), glyphs.concat());
        let (a, y, alpha) = (glyph("A", 65), glyph("ydieresis", 255), glyph("Alpha", 913));
        assert_eq!(super::latin(&font("ISO10646-1", "ISO10646", &[a.clone(), y.clone(), alpha.clone()])), Some(font("ISO8859-1", "ISO8859", &[a.clone(), y.clone()])));
        assert_eq!(super::latin(&font("ISO10646-1", "ISO10646", &[a.clone(), alpha, y.clone()])), Some(font("ISO8859-1", "ISO8859", &[a.clone(), y])));
        assert_eq!(super::latin(&font("Adobe-FontSpecific", "Adobe", &[a])), None);
    }
}
