# ADR 0055: Linux programs load shared libraries

Status: accepted, 2026-12-24

## Context

Languages keep their extensions in shared libraries: most of CRAN, and what RubyGems, CPAN, PyPI and npm have with C inside. Programs for WASI could already load libraries (`crates/runtime/src/dl.js`, `sdk/libc/dl.c`), as Java does. Programs for Linux (ADR 0032), which R, Ruby, PHP, Perl, Python and Node are, could not: `dlopen` was musl's stub for static programs.

## Decision

- **The same loader.** A library is a WebAssembly module as the [tool conventions](https://github.com/WebAssembly/tool-conventions/blob/main/DynamicLinking.md) describe it, and works on the program's memory and table. `sdk/musl/src/ldso/dlopen.c` finds, reads and initialises it; `dl.js` links it.
- **`-rdynamic` decides.** A program built with it contains all of musl and shows every function, as nobody knows what a library will ask for. It is about 3 MB larger. Other programs say at `dlopen` that they were built without it.
- **One C library.** Libraries never contain one: `cc -shared` leaves out `-lc` and its relatives. A C++ library contains its own C++ runtime, hidden, so exceptions are caught in the library that throws them.
- **Thread-local variables** of a library belong to each thread: a thread gets its copy when it first has a turn after the library was loaded, and gives it back at its end.
- **Libraries stay** after `dlclose`, as with `RTLD_NODELETE`: WebAssembly cannot take functions back.
- **R** loads what is not its own (ADR 0054); `R CMD INSTALL` compiles with URE's `cc` and `c++`.

## Limits

- A library is built for URE. Those made for Linux on x86 or ARM say so when they are loaded.
- A program cannot name a library when it is linked (`cc main.c libfoo.so`); it can load it. Libraries can name libraries.
- `dladdr` knows the library of a variable, not that of a function, and no names. `dlinfo` and `RTLD_NEXT` are errors.
- A program that is prepared for `fork` (ADR 0047) and loads libraries has not been made to work: its child would lack them.
- No Fortran: the compiler that builds R is not in URE.

## Tested

`tests/browser/dl.test.mjs` runs the same nine tests for both targets in both builds. Of musl's own tests, the four that load libraries pass (`node tests/musl/run.mjs`). `tests/browser/r.test.mjs` installs a package with C, C++, LAPACK and a `configure` script. The matrix lists the packages from CRAN that were tried.

## Rejected

- Linking extensions into the interpreters: works for those we choose, not for what a user installs.
- Everything in one `libc.so` that programs share: each process has its own memory in URE, so nothing would be shared, and every program would start more slowly.
