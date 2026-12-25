# Third-party software

The built HTML files contain the complete licence texts of every linked package. URE installs them as `/system/share/licenses/THIRD_PARTY.txt`, and Settings → Show licences opens them. `cargo xtask build` collects them from the exact packages it links.

| Software | Version | Licence | Used for |
|---|---|---|---|
| [uutils coreutils](https://github.com/uutils/coreutils) | 0.9.0 | MIT | Commands in `/system/bin` |
| [vt100](https://github.com/doy/vt100-rust) | 0.18.1 | MIT | Terminal emulation |
| [wasm-bindgen, js-sys, web-sys](https://github.com/wasm-bindgen/wasm-bindgen) | 0.2.130 | MIT OR Apache-2.0 | Browser bindings |
| [zip](https://github.com/zip-rs/zip2) | 9 | MIT | Export and import |
| [postcard](https://github.com/jamesmunns/postcard), [serde](https://serde.rs) | 1 | MIT OR Apache-2.0 | Messages and settings |
| Rust standard library, [wasi-libc](https://github.com/WebAssembly/wasi-libc) | | MIT OR Apache-2.0 (with LLVM exception for wasi-libc) | Linked into programs |

The HTML files also carry these packages, which URE unpacks into the folder. `terminfo` has 14 of the terminal descriptions of [ncurses](https://invisible-island.net/ncurses/) 6.5 (X11 licence as modified by the Free Software Foundation). `tzdata` is the [IANA time zone database](https://www.iana.org/time-zones) 2026f (public domain), as compiled by [jiff-tzdb](https://github.com/BurntSushi/jiff) 0.1.10 (MIT OR Unlicense). `clang` contains these, and installs their licences in `/usr/share/licenses/clang`:

| Software | Version | Licence |
|---|---|---|
| [LLVM: Clang, LLD, tools, libc++, libc++abi, libunwind, compiler-rt](https://llvm.org), built by [YoWASP](https://github.com/YoWASP/clang) and [wasi-sdk](https://github.com/WebAssembly/wasi-sdk) | 22.1.6 (tools), 22.1.0 (libraries) | Apache-2.0 WITH LLVM-exception |
| [wasi-libc](https://github.com/WebAssembly/wasi-libc), with parts of musl, cloudlibc, dlmalloc and musl-fts | from wasi-sdk 33 | Apache-2.0 WITH LLVM-exception, Apache-2.0, MIT, BSD-2-Clause, BSD-3-Clause, CC0-1.0 |
| [musl](https://musl.libc.org), with URE as its processor (`sdk/musl`), for programs built with `--target=wasm32-linux-musl` | 1.2.6 | MIT |
| [Linux](https://kernel.org)'s headers for programs, made by its own `make headers`, unchanged (without `scsi/`) | 6.18.70 | GPL-2.0-only WITH Linux-syscall-note, some files under other licences named in them; the note allows any program to use them |
| Khronos headers ([OpenGL ES](https://github.com/KhronosGroup/OpenGL-Registry) `GLES2`, `GLES3`, `KHR`; [EGL](https://github.com/KhronosGroup/EGL-Registry) `EGL`), in `sdk/c/khronos` with URE's platform headers | OpenGL-Registry 6af574a, EGL-Registry aa39a34 | MIT (OpenGL ES, KHR), Apache-2.0 (EGL) |

One file of LLVM's libunwind 22.1.0 (`Unwind-wasm.c`, unchanged) is compiled again with other options, so that each thread has its own exceptions.

The package `make` contains [GNU make](https://www.gnu.org/software/make/) 4.4.1, **GPL-3.0-or-later**, linked with wasi-libc. Its complete source, URE's configuration and one-line patch, and the build steps are in the package itself (`/usr/src/make`). It is a separate program: its licence does not extend to URE or to projects built with it.

The package `bash` contains [GNU Bash](https://www.gnu.org/software/bash/) 5.3.20, **GPL-3.0-or-later**, linked with wasi-libc. Its source with the 20 official patches (without manuals, translations, examples and tests), URE's patch and the build steps are in the package itself (`/usr/src/bash`). It is a separate program as well.

The package `browser` contains what loads pages in the Browser (`sdk/browser`), **AGPL-3.0**: parts of WispX Browser and the epoxy client of WispX-Rust, both changed (ADR 0048), and [Scramjet](https://github.com/MercuryWorkshop/scramjet) 2.0.67-alpha.2, unchanged from npm. The source of the first two is in the package itself (`/usr/src/browser`), and that of Scramjet at its [commit c26bfc6](https://github.com/MercuryWorkshop/scramjet/tree/c26bfc6d7f7c7f4dac52ce182a2ceab90e851823). The client's own dependencies and their licences are in `/usr/share/licenses/browser/THIRD_PARTY.txt`; one of them is [hyper-util](https://github.com/r58Playz/hyper-util-wasm) (MIT) as changed for WebAssembly, in `sdk/browser/epoxy/hyper-util`. [esbuild](https://esbuild.github.io) 0.28.2 (MIT) puts the parts together and is not shipped.

The package `toybox` contains [Toybox](https://landley.net/toybox/) 0.8.15, 0BSD, linked with wasi-libc. URE's patch is in `sdk/toybox`.

The package `lua` contains [Lua](https://www.lua.org) 5.5.1, Copyright (C) 1994-2026 Lua.org, PUC-Rio, MIT, linked with musl. It is not changed. The licence is in `/usr/share/licenses/lua`.

The package `perl` contains [Perl](https://www.perl.org) 5.44.0 with its modules, Copyright (C) 1987-2026 Larry Wall and others, **GPL-1.0-or-later OR Artistic-1.0-Perl**, linked with musl. The licences are in `/usr/share/licenses/perl`. [perl-cross](https://github.com/arsv/perl-cross) 1.6.5, under the same terms, configures its build and is not part of URE.

The package `ruby` contains [Ruby](https://www.ruby-lang.org) 4.0.10 with its standard library and the gems that come with it, Copyright (C) Yukihiro Matsumoto and others, **Ruby OR BSD-2-Clause** (some gems MIT), changed by `sdk/ruby/ure.patch`; linked with musl, [OpenSSL](https://www.openssl.org) 3.5.10 (Apache-2.0), [zlib](https://zlib.net) 1.4 (Zlib) and [libyaml](https://github.com/yaml/libyaml) 0.2.5 (MIT). The licences are in `/usr/share/licenses/ruby` and with each gem.

The package `php` contains [PHP](https://www.php.net) 8.6.1, Copyright (C) The PHP Group and contributors, **BSD-3-Clause**, changed by `sdk/php/ure.patch`, with the libraries it carries (PCRE2, Lexbor, uriparser and others, whose notices are in its source), and [Composer](https://getcomposer.org) 2.11.4 (MIT), unchanged. It is linked with musl, OpenSSL 3.5.10 (Apache-2.0), zlib 1.4 (Zlib), [curl](https://curl.se) 8.24.0 (curl), [libxml2](https://gitlab.gnome.org/GNOME/libxml2) 2.15.4 (MIT), [libzip](https://libzip.org) 1.12.1 (BSD-3-Clause), [Oniguruma](https://github.com/kkos/oniguruma) 6.9.10 (BSD-2-Clause) and SQLite 3.55.0 (public domain). The licences are in `/usr/share/licenses/php`.

The package `curl` contains [curl](https://curl.se) 8.24.0 with libcurl, Copyright (C) Daniel Stenberg and contributors (**curl**, a licence like MIT), and [OpenSSL](https://www.openssl.org) 3.5.10 (**Apache-2.0**), both unchanged; the program is linked with zlib and musl. The built-in package `zlib` contains [zlib](https://zlib.net) 1.4, Copyright (C) Jean-loup Gailly and Mark Adler (**Zlib**), unchanged. The built-in package `unzip` contains `bsdunzip` of [libarchive](https://www.libarchive.org) 3.8.12, Copyright (C) Tim Kientzle and others (**BSD-2-Clause**, some files BSD-3-Clause), unchanged, linked with zlib and musl. The package `luarocks` contains [LuaRocks](https://luarocks.org) 3.13.0, Copyright (C) Kepler Project and the LuaRocks project authors (**MIT**), unchanged.

The package `cmake` contains [CMake](https://cmake.org) 4.5.2 with `ctest`, Copyright (C) Kitware, Inc. and contributors (**BSD-3-Clause**), and the libraries that it carries (bzip2, cppdap, curl, expat, JsonCpp, libarchive, liblzma, LibRHash, libuv, nghttp2, zlib, zstd), whose licences are beside its own in `/usr/share/licenses/cmake`; and [Ninja](https://ninja-build.org) 1.13.2 (**Apache-2.0**). Both are linked with musl and libc++. Ninja is unchanged; `sdk/cmake/ure.patch` teaches CMake to replace the runtime paths of WebAssembly programs, as it does those of ELF.

The package `autotools` contains GNU [m4](https://www.gnu.org/software/m4/) 1.4.21, [Autoconf](https://www.gnu.org/software/autoconf/) 2.73 (both **GPL-3.0-or-later**, Autoconf with an exception for what it makes), [Automake](https://www.gnu.org/software/automake/) 1.20 and [Libtool](https://www.gnu.org/software/libtool/) 2.6.2 (**GPL-2.0-or-later**), Copyright (C) Free Software Foundation, Inc., and [pkgconf](https://github.com/pkgconf/pkgconf) 3.0.11 (**ISC**), Copyright (c) pkgconf authors; m4 and pkgconf linked with musl. The recipe that builds them from their unmodified sources is `crates/xtask/src/autotools.rs`; it teaches `config.guess` the name of WebAssembly. The licences are in `/usr/share/licenses/autotools`.

The package `go` contains [Go](https://go.dev) 1.27.5, Copyright 2009 The Go Authors, **BSD-3-Clause**, with a grant of patent rights, changed by `sdk/go/ure.patch`. Its tools contain [pprof](https://github.com/google/pprof) (Apache-2.0) and [demangle](https://github.com/ianlancetaylor/demangle) (BSD-3-Clause). The licences are in `/usr/share/licenses/go`.

The package `dotnet` contains [.NET](https://dotnet.microsoft.com) 10.0.16 and its SDK 10.0.405, Copyright (c) .NET Foundation and Contributors, **MIT**, with Mono changed by `sdk/dotnet/ure.patch`; and [ICU](https://icu.unicode.org) 79.1, Copyright Unicode, Inc., **Unicode-3.0**, changed by `sdk/icu/ure.patch`. What .NET contains from others is in `ThirdPartyNotices.txt`. The licences are in `/usr/share/licenses/dotnet`.

The package `r` contains [R](https://www.r-project.org) 4.6.2, Copyright (C) The R Foundation for Statistical Computing and contributors, **GPL-2.0-only OR GPL-3.0-only** (some headers LGPL-2.1-or-later), with one file replaced (`sdk/r/dynload.c`), and its LAPACK and BLAS (**BSD-3-Clause**). It is linked with [PCRE2](https://www.pcre.org) 10.50 (**BSD-3-Clause WITH PCRE2-exception**), [XZ Utils](https://tukaani.org/xz/)' liblzma 5.8.5 (**0BSD**), [bzip2](https://sourceware.org/bzip2/) 1.0.8 (**bzip2-1.0.6**), zlib, curl and OpenSSL (**Apache-2.0**), so the package as a whole is under the **GPL-3.0**. The source is R's own archive, whose address and SHA-256 are in `crates/xtask/src/r.rs`, with `sdk/r`; whoever passes the package on must offer it as well. LLVM's flang only builds it.

The package `kotlin` contains the [Kotlin](https://kotlinlang.org) compiler 2.5.0, Copyright JetBrains s.r.o. and Kotlin Programming Language contributors, **Apache-2.0**, with its script `kotlinc` changed (`crates/xtask/src/kotlin.rs`) and an archive of its classes added. What it contains from others is in its directory `license`, which the package puts into `/usr/share/licenses/kotlin`.

[Binaryen](https://github.com/WebAssembly/binaryen) 133, Apache-2.0, prepares Bash and Toybox for `fork` while building, and optimises Python. It is not part of URE.

The package `js` contains [QuickJS-ng](https://github.com/quickjs-ng/quickjs) through [rquickjs](https://github.com/DelSkayn/rquickjs) 0.15.0 (MIT), [oxc](https://github.com/oxc-project/oxc) 0.163.0 with oxc_resolver and oxc_sourcemap (MIT), [url](https://github.com/servo/rust-url) (MIT OR Apache-2.0), and their dependencies. `util.inspect` follows the layout rules of Node.js (MIT). It installs all licence texts in `/usr/share/licenses/js`.

The package `python` contains these. Their licences are in `/usr/share/licenses/python`, and those of pip and the wheels inside them:

| Software | Version | Licence |
|---|---|---|
| [CPython](https://www.python.org) with URE's patch (`sdk/python/ure.patch`), and the software it incorporates (expat, HACL*, mimalloc and others, see `incorporated-software.rst`) | 3.15.3 | PSF-2.0 and others |
| [pip](https://pip.pypa.io) with URE's patch (`sdk/python/pip.patch`), and its vendored packages | 26.3 | MIT and others |
| [zlib](https://zlib.net) / [bzip2](https://sourceware.org/bzip2/) / [liblzma](https://tukaani.org/xz/) | 1.4 / 1.0.8 / 5.8.5 | Zlib / bzip2-1.0.6 / 0BSD |
| [SQLite](https://www.sqlite.org) | 3.55.0 | Public domain |
| setuptools 84.2.1, wheel 0.48.0, hatchling 1.33.0, pluggy 1.7.0, poetry-core 2.5.0, editables 0.6, pytest 9.2.0, iniconfig 2.3.1 | | MIT |
| packaging 26.4 / flit-core 4.2.0 / pathspec 1.1.1 / trove-classifiers 2026.9.21.13 / Pygments 2.21.0 | | Apache-2.0 OR BSD-2-Clause / BSD-3-Clause / MPL-2.0 / Apache-2.0 / BSD-2-Clause |

setuptools brings its own copies of other packages, with their licences. One of them, autocommand, is under the LGPL-3.0; it is there as Python source and can be replaced.

The package `rust.urepkg`, which is made only on request, contains [Rust](https://github.com/rust-lang/rust) 1.83.0-dev with LLVM (MIT OR Apache-2.0, Apache-2.0 WITH LLVM-exception), built by [oligamiq/rust_wasm](https://github.com/oligamiq/rust_wasm). It installs Rust's copyright file and the licences in `/usr/share/licenses/rust`. The texts of the crates inside the compiler are not collected yet, so collect them before giving this package to others.

The package `javafx.urepkg`, which is made only on request, contains [OpenJFX](https://github.com/openjdk/jfx) 27 (GPL-2.0 WITH Classpath-exception-2.0), built by its own Gradle build with URE's changes (`sdk/javafx/ure.patch`, `ure.gradle`), and FreeType as OpenJDK bundles it (FTL). Its media libraries contain the parts of [GLib](https://gitlab.gnome.org/GNOME/glib) and [GStreamer](https://gstreamer.freedesktop.org) that OpenJFX carries, under the **LGPL-2.1-or-later**; they stay separate shared libraries (`libglib-lite.so`, `libgstreamer-lite.so`), which can be replaced, and their source is OpenJFX's tag with URE's patch. For MP3, AAC and video it carries [FFmpeg](https://ffmpeg.org) 8.1, unchanged and built without its GPL and non-free parts, so under the **LGPL-2.1-or-later**, as four shared libraries in `/usr/lib` that can be replaced; its licence and where its source comes from are in `/usr/share/licenses/ffmpeg`. Its `javafx.web` library, `libjfxwebkit.so`, is OpenJFX's [WebKit](https://webkit.org) (its WebCore and JavaScriptCore under the **LGPL-2.1-or-later** and BSD licences), with the copies of [ICU](https://icu.unicode.org) 77 (Unicode licence), [libxml2](https://gitlab.gnome.org/GNOME/libxml2) and [libxslt](https://gitlab.gnome.org/GNOME/libxslt) (MIT) and [SQLite](https://sqlite.org) (public domain) that OpenJFX carries; it is one shared library that can be replaced, and its source is OpenJFX's tag with URE's patch. Building it runs [Ruby](https://www.ruby-lang.org) 3.4 (with [libyaml](https://github.com/yaml/libyaml)) and GNU [gperf](https://www.gnu.org/software/gperf/) 3.3 on the machine that builds, built there from their pinned sources (`crates/xtask/src/host.rs`); nothing of them is in the package. The package installs OpenJFX's licence files and notices, those of GLib, GStreamer, libffi, WebKit, ICU, libxml2 and libxslt included, and where its source comes from, in `/usr/share/licenses/javafx`.

The package `bluej.urepkg`, which is made only on request, contains [BlueJ](https://www.bluej.org/) 6.0.1 (GPL-2.0 WITH Classpath-exception-2.0), unchanged from the generic installer that its project releases on [GitHub](https://github.com/k-pet-group/BlueJ-Greenfoot/releases/tag/BLUEJ-RELEASE-6.0.1), with the libraries that BlueJ distributes with it (Apache-2.0, MIT, BSD-3-Clause, EDL-1.0, EPL-2.0 and others, which its `THIRDPARTYLICENSE.txt` lists jar by jar; XOM is under the **LGPL-2.1**, a separate jar that can be replaced). The package installs `LICENSE.txt`, `THIRDPARTYLICENSE.txt` and `README.TXT` in `/usr/share/licenses/bluej`. That file refers to a `thirdpartylicenses` folder that the generic installer does not contain; it names each library's licence and where its full text is.

The package `x11.urepkg`, which is made only on request, contains parts of [X.Org](https://www.x.org): the X server 26.1.0 with URE's patch and backend (`sdk/x11`), libX11 1.8.14, libxcb 1.17.0 and the other libraries, programs and fonts that `crates/xtask/src/x11.rs` lists with their versions, pixman, and [xkeyboard-config](https://www.freedesktop.org/wiki/Software/XKeyboardConfig/) 2.48 (MIT, X11, HPND and similar licences); [zlib](https://zlib.net) 1.4 (Zlib), [Expat](https://libexpat.github.io) 2.11.0 (MIT), [libpng](http://www.libpng.org) 1.6.59 (libpng-2.0), [FreeType](https://freetype.org) 2.15.0 (FTL), [fontconfig](https://www.fontconfig.org) 2.16.0 (HPND and similar) and fonts of [DejaVu](https://dejavu-fonts.github.io) 2.37 (Bitstream Vera). Their licences are in `/usr/share/licenses/x11`.

The package `sdl.urepkg`, made only on request, contains [SDL](https://www.libsdl.org) 3.4.22 (Zlib). The package `fltk.urepkg`, made only on request, contains [FLTK](https://www.fltk.org) 1.4.5, unchanged (LGPL-2.0 with exceptions that allow static linking). Both have the X11 libraries that they need inside.

Everything linked into URE itself uses permissive licences. GNU make, GNU Bash, Python and the Browser's engine are separate programs that the HTML files carry along, together with their source code. `cargo metadata` and the file above are authoritative.

Not shipped: [wasi-testsuite](https://github.com/WebAssembly/wasi-testsuite) (`tests/conformance`, licence included there), playwright-core (Apache-2.0), wabt (Apache-2.0).
