# Phase 5: first language toolchains

Status: all seven steps done, 2026-12-16. Step 7 went further than planned: Rust compiles and links in URE, as a package that is made on request ([ADR 0012](../architecture/decisions/0012-rust-compiler.md)).

Goal: write, build and run real C, C++ and JavaScript/TypeScript projects inside URE, with a window of their own, and nothing sent to a server. Spec: master guide, sections 25-29, 41, 43-45 and "Phase 5".

| Step | Result | Proof |
|---|---|---|
| 1. Packages | `.urepkg` files; `pkg install/list/info/files/check/remove`; double-click in Files | Native tests; install, damage, interrupt, upgrade, remove |
| 2. C and C++ | `clang.urepkg`: Clang/LLD 22.1.6 and libc/libc++ with exceptions; `clang`, `clang++`, `ar`, `nm`... | Browser tests build multi-file C and C++ projects from the terminal |
| 3. Windows | USI surface calls, a C header and a Rust module; keyboard, mouse, resize, close | A C program built inside URE opens a window and reacts |
| 4. Shell language | `if for while case`, functions, `$(...)`, `$((...))`, here-documents, subshells | Native tests against expected POSIX results |
| 5. Processes for C | `posix_spawn`, `waitpid`, `system`, `popen`, `pipe`; then `make` | A Makefile project builds |
| 6. JavaScript and TypeScript | `js`: QuickJS and a TypeScript compiler front end, as a Rust WASI program | Modules, `node:fs`, TypeScript sample project |
| 7. Rust | Evaluate the existing builds of rustc for WASM; adopt one only if its origin can be trusted and it can be reproduced | A written decision |

Rules that hold throughout: downloads are pinned by hash and checked; licences ship with each package; limits go into the compatibility matrix; the HTML file stays one file, and packages are optional extra files that end up in the user's folder.
