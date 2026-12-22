# ADR 0036: Java starts from an archive of loaded classes

Status: accepted, 2026-12-22.

**Problem.** Java loaded and checked its class library anew at every start: about 450 classes for `Hello`, 3,000 to 4,000 for the compiler or a window. In an interpreter that was most of the time a small program took.

**Decision.** HotSpot's class data sharing is built in (`--with-jvm-features=cds`). The `java` package contains `bin/classes.jsa`, where the classes lie as the JVM has them in memory, and the JVM reads that file at its start.

- Only the same JVM can write the archive, as it holds the JVM's own structures with 32-bit pointers. So `cargo xtask packages java` runs the finished Java once in URE (`sdk/java-archive/archive.mjs`, in Chrome), which therefore needs `dist/ure.html`. The programs `Common.java` and `Windows.java` beside it and the compiler are run there, and the classes they load are archived.
- One archive has everything. Its size hardly matters: `Hello` starts equally fast from 6 MB and from 28 MB, while a second archive would have to be chosen by the user.
- What URE's compiler to WebAssembly made for a method (ADR 0034) is not archived, as it is only good in the process that made it.
- If the archive does not fit, for example with `--patch-module`, HotSpot goes on without it, as on Linux.

**Also changed: memory.** The JVM reserves addresses for its whole heap and uses parts of them later. URE's `mmap` cleared such a part again although nobody had used it. It now remembers for each page of a reservation whether it can hold anything but zeros.

**Measured** in the single-threaded build on the machine that builds URE, 2026-12-22:

| | before | with both |
|---|---|---|
| `java Hello` | 660 ms | 290 ms |
| `javac Hello.java` | 3,250 ms | 1,830 ms |
| a Swing window with tabs, a tree and a table, until it is drawn and closed | 3,270 ms | 1,570 ms |

**Limits.** Java objects are not archived (HotSpot does that only on 64 bits), so the module system is still set up at each start, in about 50 ms. The archive takes 28 MB in the user's folder.
