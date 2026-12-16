# ADR 0001: Execution host, USI transport, and WASI strategy

Status: accepted for Phases 1-5, 2026-12-15; updated the same day by ADR 0005 (Rust, two builds) and after testing in the browser. Evidence: `prototypes/p1-host-risks`, `prototypes/p2-component` (Chrome 158).

## Problem
Programs and language runtimes make *synchronous* system calls. Browser storage and messaging are *asynchronous*. Browsers provide neither WASI nor a component loader.

## Options
| Option | Finding |
|---|---|
| A. `SharedArrayBuffer` + `Atomics.wait` RPC from process worker to kernel worker | 20 µs per call. Needs cross-origin isolation (COOP/COEP headers). |
| B. JSPI (`WebAssembly.Suspending`/`promising`) | 28-34 µs per call. Needs no isolation. Ships in Chrome 137+; other engines are still rolling it out, so detect it. |
| C. Preload all files in memory (as `browser_wasi_shim` does) | No blocking stdin or pipes, unbounded memory, no shared live VFS. |
| D. Wasmer JS SDK | Brings its own filesystem and process model, which would compete with USI. 5.6 MB. |
| E. Everything as components through jco | Works for WASI 0.2 in Chrome. jco calls browser support experimental, and defers browser WASI 0.3 shims. |

## Decision
1. The browser's own WebAssembly engine runs core modules. URE supplies the imports.
2. **USI is a versioned set of typed system calls** (`crates/usi`). It has two interchangeable transports: A in the multithreaded build when isolated, otherwise B. If neither exists, URE says it cannot run WASM processes.
3. **WASI Preview 1 is a thin adapter over USI**, written once for both transports. Preview 1 comes first because the tools we need use it today: uutils coreutils 0.9.0 and YoWASP's Clang/LLD 22 are both plain Preview 1 command modules.
4. Components (0.2, later 0.3) will use jco's `--instantiation async` output with imports mapped to USI. The prototype proves the path; it is **not implemented** in URE yet, and the loader says so when given a component.

## Cannot do
Run native ELF/PE/Mach-O (by design), `fork()`, threads in the single-threaded build, or deliver catchable signals to a WASM program.

## Two findings from running real programs
- **Working directory.** wasi-libc starts every program in `/` and strips the leading slash before calling the host, so the host cannot tell `/tmp/x` from `tmp/x`. Programs built by URE link `tools/enter-cwd.c`, which enters `$PWD` before `main` and marks the module with a `ure.cwd` section. Other programs get every top-level directory as a preopen plus `.`; for them a *relative* path that starts with the name of a top-level directory (`tmp/x`) is taken as absolute.
- **Address space.** Each WASM memory reserves gigabytes, and Chrome allows about a terabyte: the 62nd simultaneous program fails. The kernel refuses beyond 56 programs and threads with a clear error. A worker blocked in `Atomics.wait` is freed only after seconds, so ending processes are woken first.

## Licensing and size
No runtime dependency. jco is Apache-2.0 WITH LLVM-exception if adopted.

## Evolution
Programs never see the transport. New ABIs are new adapters over the same calls. The process runtime ships in the same file as the kernel, so they cannot disagree today; `Version` exists for programs that use USI directly.
