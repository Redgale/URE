# ADR 0012: Rust as an experimental package that is made on request

Status: accepted, 2026-12-16.

**Problem.** The guide asks for Rust, and the plan for phase 5 set a condition: adopt an existing build of rustc for WebAssembly only if its origin can be trusted and it can be reproduced.

**Evaluated**

| Project | State on 2026-12-16 |
|---|---|
| [oligamiq/rust_wasm](https://github.com/oligamiq/rust_wasm) v3.0.0 | Rust 1.83-dev with LLVM, 30 MB, and libraries for many targets. MIT OR Apache-2.0. Built in public by GitHub Actions from a pinned commit (`cf327c20`, September 2024) |
| [Mearman/wasm-rustc](https://github.com/Mearman/wasm-rustc) | Built in 2026. GitHub finds no licence for the project |
| [seo-rii/wasm-rust](https://github.com/seo-rii/wasm-rust) | Archived |
| Building it ourselves | Not tried. Rust has no official build of its compiler for WebAssembly |

**Finding.** The first one runs in URE's multithreaded build as it is. Its only gap is the last step: a compiler built for WASI cannot start a linker. URE can, so `rustc` is a small program (`crates/rust`) that runs the compiler and then `wasm-ld` from the package `clang`. Optimised, a 20-line program with collections takes about 4 seconds, including loading the compiler.

**Decision.** The condition is only half met. The source and the build steps are public, but the result has no attestation, and nobody here has rebuilt it. So:

- `cargo xtask packages` does not make this package. `cargo xtask packages rust` does, with both downloads pinned by hash.
- It is called experimental wherever it is named.
- The compiler and what it produces are confined like every program: to URE's folder and the permissions given, without a network.

It becomes a normal package once it has been rebuilt from source with the same result, or an official build exists.

**Tested** (`tests/browser/rust.test.mjs`, multithreaded build): modules, traits, derives, collections, files, standard input, exit codes, a library used by a program, `--test`, panics, compiler errors.

**Limits**

- Only in `ure-mt.html`, because the compiler needs threads. `ure.html` refuses it with an explanation.
- Rust 1.83: no 2024 edition. No cargo, so crates must be compiled one by one. No procedural macros, so no `serde` derive.
- Programs are `wasm32-wasip1`: no threads, no `std::process`, no `std::net`. A panic ends the program with code 134 instead of 101.
- `#[link(name = "…")]` in the source is not seen by the linker step. Use `-l`.
