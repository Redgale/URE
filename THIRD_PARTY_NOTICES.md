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

The HTML files also carry three packages, which URE unpacks into the folder. `clang` contains these, and installs their licences in `/usr/share/licenses/clang`:

| Software | Version | Licence |
|---|---|---|
| [LLVM: Clang, LLD, tools, libc++, libc++abi, libunwind, compiler-rt](https://llvm.org), built by [YoWASP](https://github.com/YoWASP/clang) and [wasi-sdk](https://github.com/WebAssembly/wasi-sdk) | 22.1.6 (tools), 22.1.0 (libraries) | Apache-2.0 WITH LLVM-exception |
| [wasi-libc](https://github.com/WebAssembly/wasi-libc), with parts of musl, cloudlibc, dlmalloc and musl-fts | from wasi-sdk 33 | Apache-2.0 WITH LLVM-exception, Apache-2.0, MIT, BSD-2-Clause, BSD-3-Clause, CC0-1.0 |

The package `make` contains [GNU make](https://www.gnu.org/software/make/) 4.4.1, **GPL-3.0-or-later**, linked with wasi-libc. Its complete source, URE's configuration and one-line patch, and the build steps are in the package itself (`/usr/src/make`). It is a separate program: its licence does not extend to URE or to projects built with it.

The package `bash` contains [GNU Bash](https://www.gnu.org/software/bash/) 5.3.20, **GPL-3.0-or-later**, linked with wasi-libc. Its source with the 20 official patches (without manuals, translations, examples and tests), URE's patch and the build steps are in the package itself (`/usr/src/bash`). It is a separate program as well.

The package `toybox` contains [Toybox](https://landley.net/toybox/) 0.8.15, 0BSD, linked with wasi-libc. URE's patch is in `sdk/toybox`.

[Binaryen](https://github.com/WebAssembly/binaryen) 133, Apache-2.0, prepares both for `fork` while building. It is not part of URE.

The package `js` contains [QuickJS-ng](https://github.com/quickjs-ng/quickjs) through [rquickjs](https://github.com/DelSkayn/rquickjs) 0.15.0 (MIT), [oxc](https://github.com/oxc-project/oxc) 0.163.0 with oxc_resolver and oxc_sourcemap (MIT), [url](https://github.com/servo/rust-url) (MIT OR Apache-2.0), and their dependencies. `util.inspect` follows the layout rules of Node.js (MIT). It installs all licence texts in `/usr/share/licenses/js`.

The package `rust.urepkg`, which is made only on request, contains [Rust](https://github.com/rust-lang/rust) 1.83.0-dev with LLVM (MIT OR Apache-2.0, Apache-2.0 WITH LLVM-exception), built by [oligamiq/rust_wasm](https://github.com/oligamiq/rust_wasm). It installs Rust's copyright file and the licences in `/usr/share/licenses/rust`. The texts of the crates inside the compiler are not collected yet, so collect them before giving this package to others.

Everything linked into URE itself uses permissive licences. GNU make and GNU Bash are separate programs that the HTML files carry along, together with their source code. `cargo metadata` and the file above are authoritative.

Not shipped: [wasi-testsuite](https://github.com/WebAssembly/wasi-testsuite) (`tests/conformance`, licence included there), playwright-core (Apache-2.0), wabt (Apache-2.0).
