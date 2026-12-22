# Roadmap

Phases follow the master guide (sections 60 onwards).

| Phase | Scope | Status |
|---|---|---|
| 0 | Audit, prototypes, ADRs | Done 2026-12-15 |
| 1-4 | First vertical slice: boot, root folder, VFS, processes, desktop | [Done 2026-12-15](plans/2026-12-15-first-vertical-slice.md), with the gaps below |
| 5 | Packages, C/C++, make, shell language, program windows, JS/TS, Rust | [Done 2026-12-16](plans/2026-12-16-phase-5-toolchains.md); Rust is experimental |
| 5½ | Desktop from files, shortcuts, C/C++/make/JS in the HTML file, Bash | [Done 2026-12-16](plans/2026-12-16-desktop-and-bash.md) |
| 6 | Python and pip | [Done 2026-12-17](plans/2026-12-17-python.md), from files: there is no network |
| 6½ | Threads for C, C++ and Python | [Done 2026-12-17](plans/2026-12-17-threads.md); they take turns |
| 7 | JVM: OpenJDK 25, AWT and Swing in URE windows, Maven | [Done 2026-12-19](plans/2026-12-19-java.md) ([windows and Maven](plans/2026-12-19-java-windows.md)); interpreted, so slow; no JNI libraries of one's own yet |
| 8 | A real Java desktop application: jEdit, then JavaFX for BlueJ | [jEdit done 2026-12-19](plans/2026-12-19-jedit.md); [JavaFX and BlueJ](plans/2026-12-19-javafx.md) done as well |
| 9 | [Linux programs](plans/2026-12-21-linux.md) from unmodified source, with musl and Linux's system calls ([ADR 0032](architecture/decisions/0032-linux-programs.md)) | Steps 1 and 2 of 7 done 2026-12-21: files, terminals, time, identity; processes, signals, threads, sockets, event loops |
| 10-12 | More ecosystems, `.urepkg`, hardening | Planned |

## Gaps to close first
1. **Permissions, symbolic links and named pipes.** The browser stores none of them. URE would have to keep them itself, in `/.ure`. They cause most of what still fails in Bash's own test suite.
2. **A sample project for each language** in the folder, so that a new user has something to run.
3. **Packages are not signed.** The hash inside a package shows damage, not who made it.
4. **Permission loss in a real browser** has no automated test, because Chrome offers no way to revoke folder access from a test.
5. **Windows and macOS** have not been tried: case-insensitive names, Safari.

## Highest risks
1. **JVM speed**: OpenJDK runs in its interpreter (Zero), so Java programs are many times slower than on a desktop JVM. A compiler to WebAssembly at run time would be a project of its own.
2. **rustc in the browser**: works, but relies on one person's build of a two-year-old version ([ADR 0012](architecture/decisions/0012-rust-compiler.md)).
3. **Address space**: about 60 simultaneous programs per tab in Chrome. Parallel builds must limit themselves.
4. **Registry CORS**: PyPI allows requests from pages; others must be measured. The file's security policy also forbids all network access today, so networking needs its own decision.
