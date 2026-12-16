# ADR 0005: One HTML file, Rust to WASM, and two builds

Status: accepted, 2026-12-15. Requirements from the product owner. Supersedes parts of ADRs 0001-0004 where noted. Evidence: `prototypes/p3-file-origin`.

## Requirements
1. URE ships as **one self-contained HTML file**. Choosing a folder installs the OS there, and everything after that is stored there.
2. There is a **single-threaded** and a **multithreaded** build.
3. UI and logic not already coming from an upstream WASM program are **Rust compiled to WASM**.

## What works from `file://` (Chrome 158)
| Works | Does not |
|---|---|
| Folder picker and drop, writes to the folder from a worker, permission after restart, IndexedDB, Web Locks, nested blob workers, JSPI | OPFS (`SecurityError`), `SharedArrayBuffer` (cannot be isolated without response headers) |

## Decision
| | `ure.html` (single-threaded) | `ure-mt.html` (multithreaded) |
|---|---|---|
| Opens from | Double-click, or any web server | A server sending COOP/COEP (`cargo xtask serve`) |
| System calls | Messages + JSPI | Shared memory + `Atomics.wait` |
| Threads inside one program | No | Yes, WASI threads |
| Separate workers for kernel and each process | Yes | Yes |

"Single-threaded" means no shared memory and one thread per program. Programs still run in their own workers in both builds; without that, an infinite loop would freeze the desktop and could not be stopped (guide 13).

- Rust workspace: `usi` (contract), `vfs`, `kernel` (both free of browser code, tested natively), `web` (desktop and browser host), `runtime` (process side), `ure-sys` (guest SDK), `sh` (the shell).
- The **shell is now an ordinary WASM program**, not privileged built-in code.
- JavaScript is limited to what Rust cannot express: worker start-up, wasm-bindgen output and JSPI wrapping.
- WASM and the system image are embedded gzipped and unpacked with `DecompressionStream`.
- The desktop uses real DOM elements driven from Rust, for accessibility and text input. The terminal is the `vt100` crate (MIT) drawn as DOM rows, replacing xterm.js; rows give native text selection, copying and screen-reader access.
- The **journal lives in IndexedDB** in both builds (changes ADR 0002). Appends are asynchronous, so a tab crash can lose the last few milliseconds of writes.

## Measured (Chrome 158, Linux, SSD)
| | Single-threaded | Multithreaded |
|---|---|---|
| File size | 4.9 MB | 4.9 MB |
| Set up an empty folder, up to the desktop | 0.8 s | 0.8 s |
| Start and finish one small program from the shell | about 25 ms | about 23 ms |
| `cat big \| wc -c`, 100 MB | 1.1 s | 0.9 s |
| `sha256sum`, 100 MB | 1.3 s | 1.1 s |
| Create 500 files with `split` | 3.2 s | 3.4 s |

Single runs; the two builds are close enough that the single-threaded file is the sensible default.

## Cannot do
Threads when opened from disk. Work without JSPI in the single-threaded build (Chrome 137+ and Firefox 161 have it). Keep the HTML tiny: it carries the OS.

## Evolution
Both builds share all code behind one `threads` feature. `document-isolation-policy` or similar may later allow isolation without a server.
