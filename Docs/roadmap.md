# Roadmap

Phases follow the master guide (sections 60 onwards).

| Phase | Scope | Status |
|---|---|---|
| 0 | Audit, prototypes, ADRs | Done 2026-12-15 |
| 1-4 | First vertical slice: boot, root folder, VFS, processes, desktop | [Done 2026-12-15](plans/2026-12-15-first-vertical-slice.md), with the gaps below |
| 5 | Packages, C/C++, make, shell language, program windows, JS/TS, Rust | [Done 2026-12-16](plans/2026-12-16-phase-5-toolchains.md); Rust is experimental |
| 5½ | Desktop from files, shortcuts, C/C++/make/JS in the HTML file, Bash | [Done 2026-12-16](plans/2026-12-16-desktop-and-bash.md) |
| 6 | Python and pip | [Done 2026-12-17](plans/2026-12-17-python.md) |
| 6½ | Threads for C, C++ and Python | [Done 2026-12-17](plans/2026-12-17-threads.md); they take turns |
| 7 | JVM: OpenJDK 25, AWT and Swing in URE windows, Maven | [Done 2026-12-19](plans/2026-12-19-java.md) ([windows and Maven](plans/2026-12-19-java-windows.md)); interpreted, so slow at first; no JNI libraries of one's own yet |
| 8 | A real Java desktop application: jEdit, then JavaFX for BlueJ | [jEdit done 2026-12-19](plans/2026-12-19-jedit.md); [JavaFX and BlueJ](plans/2026-12-19-javafx.md) done as well |
| 9 | [Linux programs](plans/2026-12-21-linux.md) from unmodified source, with musl and Linux's system calls ([ADR 0032](architecture/decisions/0032-linux-programs.md)) | Done 2026-12-25: also `fork`, X11, SDL, FLTK and GTK 3 |
| 10 | More languages and tools as packages: Node.js, Perl, Ruby, PHP, Go, .NET, R, Kotlin, CMake, Autotools, Git | Done 2026-12-25 |
| 11 | Network, and a browser for pages of the web | Done 2026-12-23 |
| 12 | A desktop program from its repository to its window, inside URE ([ADR 0064](architecture/decisions/0064-a-program-from-its-repository.md)) | Done 2026-12-25 with Geany. This is URE 1.0 |

URE 1.0 is the end of this plan. Nothing further is under way.

## Known gaps
What somebody who goes on would find first. Limits for users are in the [README](../README.md#known-limits).

1. **System V IPC** is missing.
2. **Packages are not signed.** The hash inside a package shows damage, not who made it.
3. **Permission loss in a real browser** has no automated test, because Chrome offers no way to revoke folder access from a test.
4. **Windows and macOS** are not tested by the project, and Safari has not been tried.
5. **Qt, GTK 4, Wayland, SSH, cargo** and R's windows were left out on purpose.

## Highest risks
1. **JVM speed**: methods that run often become WebAssembly ([ADR 0034](architecture/decisions/0034-java-to-webassembly.md)), but starting a large program still takes seconds, most of it spent loading classes.
2. **rustc in the browser**: works, but relies on one person's build of a two-year-old version ([ADR 0012](architecture/decisions/0012-rust-compiler.md)).
3. **Address space**: about 60 simultaneous programs per tab in Chrome. Parallel builds must limit themselves.
4. **The network depends on a wisp server** that somebody else runs ([ADR 0033](architecture/decisions/0033-network.md)). It sees where programs connect.
