# ADR 0057: `cc` makes programs for Linux, and links them with shared libraries

Status: accepted, 2026-12-24. Completes ADR 0032 (Linux programs) and 0055 (their libraries).

## Context

`cc hello.c` made a program for WASI, which has no signals, terminals or sockets as Linux has them. Programs for Linux needed `--target=wasm32-linux-musl`, which no Makefile written elsewhere says. They also could not name a shared library when linked: `cc main.c -lfoo` found only `libfoo.a`.

## Decision

- **Without a target, `cc`, `c++`, `clang` and `clang++` make programs for Linux.** `--target=wasm32-wasip1` makes them for WASI, as before. Python is a WASI program, so its `sysconfig` names that target for extensions.
- **The same comes along:** `-lffi`, and `ure.h` for windows and sound, whose errors are then Linux's numbers.
- **Shared libraries are found as linkers for Linux do:** by folder, in each the `.so` before the `.a`; `-static` and `-Bstatic` take archives; `-rpath` with `$ORIGIN` counts. `/usr/local/lib` and `/usr/lib` are searched too.
- **The program is not compiled for it.** LLVM's linker names libraries only in position-independent programs, which nobody asks for. `crates/cc/src/shared.rs` gives it instead:
  - a list of the libraries' functions, which the program then imports;
  - an archive with room for each of their variables, of which the linker takes those that the program uses: "copy relocations", as on Linux. Nothing in a library says how long a variable is, so it ends where the next one begins.
- **Two sections** in the finished file say the rest: the names of the libraries and folders, and a small module of functions, one for each the program calls, which call through a table. That module is made at link time, because only the file has the types.
- **Loading** happens before anything of the program runs (`__ure_libraries_begin` in `dlopen.c`). The library's functions go into that table, and into the program's own table where it has their addresses, so that a function has one address. The program's copies get the variables' first values; the library then uses the copies too.
- Such a program is linked as with `-rdynamic`, as its libraries need its C library.

## What the comparison with Linux brought

The programs that `toolchain.test.mjs` compares with Linux had only been compiled for WASI. For Linux they found:

- A thread that computes and never waits for another kept all others waiting. Now, at the end of any system call, a thread that has had its turn for 5 ms passes it on.
- Signals that waited while blocked came in the wrong order: the next one's handler ran inside the first one's preparation.
- `mincore` and `getcpu` were missing. `pthread_join` on a detached thread ended the program, as musl has it; it now returns `EINVAL` as with glibc.

## Speed

One computer, Chrome 157, multithreaded build. Compiling and linking `hello.c`: 170–190 ms for Linux, 195 ms for WASI. `hello.cc` with `<iostream>`: 2.8–3.0 s for both. Starting: 12–20 ms for both. Size of `hello`: 26 KB against 282 KB. A program with a named library is 780 KB and starts in 20–27 ms.

## Limits

- `configure` still gets `enable_shared=no` from `config.site`: Libtool would compile everything twice. `--enable-shared` works for who wants it.
- The address of a function that the program defines and a library also has is not the same in both: a library uses its own first.
- Functions are looked for when the program starts, not at the first call. A missing one is reported then.

## Tested

`tests/browser/toolchain.test.mjs` compares processes, POSIX, Linux's interfaces, libffi and threads with the same programs on Linux, for both targets and in both builds. `dl.test.mjs` links a program with a library that needs another: functions, variables with aliases, addresses, thread-local variables, the order of constructors, `$ORIGIN`, `LD_LIBRARY_PATH`, `-static`, and the messages when a library or a function is missing. The same script printed the same on Linux.

## Rejected

- Compiling everything as position-independent code: slower programs, and objects made with other options would still fail.
- Letting the browser write new addresses into the program's code at each start: the browser could not keep the compiled program.

**`gcc` and `g++` (2026-12-25).** Both start Clang, as on macOS: many build scripts and package managers, such as LuaRocks, call them by name. `gcc --version` says that it is Clang. `/usr/local/bin` comes first in `PATH`, as on Linux, since `make install` puts programs there.
