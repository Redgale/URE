# ADR 0007: C and C++ use an unmodified Clang, started by a small driver

Status: accepted, 2026-12-16.

**Decision.** The `clang` package combines two upstream releases, pinned by hash in `crates/xtask/src/packages.rs`:

- **YoWASP Clang/LLD 22.1.6**, one WASI Preview 1 program containing Clang, LLD and the LLVM tools. It runs in URE unchanged.
- **wasi-sdk 33** sysroot: wasi-libc, and libc++ 22.1.0 built with exceptions. Versions must match: the unwinder of wasi-sdk 35 (LLVM 23) does not link with code from Clang 22.

**The driver.** Clang normally starts its compiler and linker steps as programs, which WASI cannot do. `crates/cc` asks for the steps with `clang -###` and runs them as URE processes. It also sets what Unix sources expect and wasi-sdk leaves off: C++ exceptions, `setjmp`, an 8 MB stack (the default of 64 KB overflows silently into data), and wasi-libc's emulation of signals, `mmap` and `clock()`. Every default comes before the user's options, so it can be overridden.

**Consequences.** Exceptions need a browser with the final WebAssembly exception proposal, as Chrome 158 and Firefox 161 have. Programs are ordinary `wasm32-wasip1` modules, but those using exceptions also need such a runtime outside URE.

**Limits.** Only `wasm32-wasip1`: no threads, no shared libraries. Signal handlers run only for signals the program raises itself. No debugger. The compiler build has LLVM's internal checks on, which makes it slower.

**Alternatives.** Building LLVM ourselves (hours per build, no gain yet); Emscripten (its output depends on JavaScript and its own file system); clang-wasi (older LLVM 19, unknown maintainer).
