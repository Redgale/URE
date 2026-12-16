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

All linked packages use permissive licences. `cargo metadata` and the file above are authoritative.

Not shipped: [wasi-testsuite](https://github.com/WebAssembly/wasi-testsuite) (`tests/conformance`, licence included there), playwright-core (Apache-2.0), wabt (Apache-2.0).
