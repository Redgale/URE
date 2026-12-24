# Plan: `cc` makes programs for Linux

**Goal.** `cc hello.c`, `make` and build scripts that call `cc` by that name make programs that get what Linux programs get (ADR 0032): processes, signals, terminals, sockets, libraries. Today that needs `--target=wasm32-linux-musl`, which no script written elsewhere says. `config.site` helps those of Autoconf only (ADR 0056).

## 1. The default

- `cc`, `c++`, `clang`, `clang++` without a target: Linux. `--target=wasm32-wasip1` (also `wasm32-wasi`, `wasm32-unknown-wasip1`): as before.
- Test first: `tests/browser/toolchain.test.mjs` for both targets, as `dl.test.mjs` does.
- Python is a WASI program: `CC`, `CXX`, `LDSHARED` and the rest in `sdk/python/pack.py` must name its target. The same for libraries that Java programs load, if a test does so.
- `ure.h` in `/usr/include`, with the numbers of errors that Linux has. `paint.c` and `triangle.c` for both.
- `-lffi` for Linux: `ffi.c` of `sdk/libc` on the same imports. Then the gem `ffi`.

## 2. Speed

Measure before and after: time to compile and start `hello.c` and `hello.cc`, the size of the program, and a file-heavy one. The step after linking (`casts::program`) must not be felt.

## 3. Naming libraries when linking

`cc main.c -lfoo` with only `libfoo.so` there, and what Libtool makes of it: the program names the library in its `dylink.0` section or a section of ours, and `dlopen.c` loads those before `main`. Then `enable_shared=no` can leave `config.site`.

## 4. `fork` in programs that users compile

A child that returns from the function that called `fork` needs Asyncify (ADR 0047), which is Binaryen's. Find out what it costs: Binaryen in URE, or our own pass in `casts`, only for programs that call `fork` and not only `exec` after it.

## 5. By hand, over the network

Unmodified programs with their own build systems, as they come: `configure` (nano, less, tmux with ncurses), plain Makefiles (Lua, SQLite, Redis), CMake if it can be had. The gem `sqlite3`.
