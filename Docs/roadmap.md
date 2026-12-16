# Roadmap

Phases follow the master guide (sections 60 onwards).

| Phase | Scope | Status |
|---|---|---|
| 0 | Audit, prototypes, ADRs | Done 2026-12-15 |
| 1-4 | First vertical slice: boot, root folder, VFS, processes, desktop | [Done 2026-12-15](plans/2026-12-15-first-vertical-slice.md), with the gaps below |
| 5 | C/C++ (Clang/LLD as a URE process), JS/TS, Rust; first GUI SDK | Next |
| 6 | Python and pip | Planned |
| 7-8 | JVM, then a real Java desktop application | Planned; needs a JVM licensing decision |
| 9-11 | More ecosystems, `.urepkg`, hardening | Planned |

## Gaps to close first
1. **Shell language**: `$(...)`, `if`/`for`/`while`, functions, here-documents. Build tools need them; porting an existing POSIX shell should be compared with extending ours.
2. **Spawning from ordinary WASI programs**: Preview 1 has no such call, so `make`, `xargs` or `env CMD` cannot start programs yet. Needs a libc extension or WASI 0.3.
3. **Permission loss in a real browser** has no automated test, because Chrome offers no way to revoke folder access from a test.
4. **Windows and macOS** have not been tried: case-insensitive names, forbidden names such as `aux` or `a:b`, Safari.

## Highest risks
1. **JVM**: CheerpJ is proprietary. Its terms and self-hosting need checking before any dependency.
2. **rustc in the browser**: no maintained build found so far. Rust may lag C/C++.
3. **Address space**: about 60 simultaneous programs per tab in Chrome. Parallel builds must limit themselves.
4. **Registry CORS**: must be measured per registry. The file's security policy also forbids all network access today, so networking needs its own decision.
