# ADR 0059: How `cc` gets its output from Clang, link-time optimization and common variables

Status: accepted, 2026-12-25. Adds to ADR 0032, 0039 and 0057.

## Context

Unmodified programs (ncurses, less, nano, SQLite, Redis) were built inside URE with their own `configure` and Makefiles. Most of what they met was slow or missing in `cc`:

- LLVM writes an object file and then goes back to every place that refers to something else, with several system calls for each. That was most of the time that a large file took.
- Clang writes text (`-E`, `-S`) word by word.
- Redis is linked with `-flto`, and relies on common variables: several files that declare the same one without `extern`. LLVM cannot write those for WebAssembly and stops.
- Names inside the C library, such as `fill`, collided with functions of programs.

## Decision

- **Clang writes objects into a pipe**, where it cannot go back and so completes them in memory. `cc` then replaces the old file as a whole. If compiling fails, no half-written file is left, and `-o /dev/null` works.
- **Small writes are gathered** by the runtime for the descriptor that `URE_GATHER` names, up to 16 KB (ADR 0039). `cc` sets it to 1 for its compilers and to 2 for Clang's plan.
- **`-flto`**: the linker compiles then, so it gets the options for exceptions and `setjmp` that the compiler has.
- **`-fcommon`**: the file is compiled to LLVM's language, `common` is exchanged for `weak`, and that is compiled further. The linker keeps one of several weak variables.
- **`LIBRARY_PATH`** counts, after the folders that the command names.
- **The C library takes no names that belong to programs.** Its inner imports are called `__ure_import_*`, and its build stops if another one is left.

- **In a new folder, files arrive in the order in which they are needed** (`first` in `crates/xtask/src/packages.rs`): programs, what compiles C for Linux, C++, and last Linux's own headers and WASI's. A browser writes about 500 files in a second, and Clang itself used to come after 2,700 headers: `cc` waited 12 s, now 6 s. The HTML file is 0.5 MB larger, because files of one kind are further apart.

- **Clang's plan is kept** (`cc::Plan`). `cc` asks `clang -###` what to do, which starts the whole compiler once more for each file. Plans for files with the same options differ only in names, so `cc` keeps one in `~/.cache/cc-plans` (at most 200) and fills in the names. It does so only for one C or C++ source with `-c`, a plan of one step and no warning. The plan belongs to the folder, the options, the environment and the compiler's own file. Everything else is planned by Clang as before. A small C file takes 47 ms instead of about 82 ms.

## Speed

Chrome 157, multithreaded build, one computer, one run each, in seconds:

| | Before | Now |
|---|---|---|
| `sqlite3.c` with `-O0` | 25.6 | 5.2 |
| `sqlite3.c` with `-O2` | 62 | 35 |
| `sqlite3.c` with `-O2 -g` | 162 | 42 |
| `c++ -E` of a file with `<iostream>` | 65 | 5-7 |
| ncurses 6.5: `configure` (with ADR 0039's signals) | 146 | 100 |
| ncurses 6.5: `make` | 153 | 68 |

## Limits

- Of common variables with different sizes the largest should win, as on Linux. Here the linker keeps the first, which may be smaller. Programs that declare the same variable alike, as nearly all do, are not affected.
- In a new folder the first compilation waits about 6 s, until URE has unpacked the compiler there. After that the first one takes 0.3 s.

## Alternatives

Changing Clang's file output itself would need our own build of LLVM. Refusing `-fcommon` would be more honest about sizes, but programs written before GCC 10 need it.
