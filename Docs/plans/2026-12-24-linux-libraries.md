# Plan: shared libraries for Linux programs (branch `dev/linux-libraries`)

Goal: `dlopen` works in programs for the target `linux` as it does for WASI (ADR 0043's loader, `crates/runtime/src/dl.js`), `cc -shared` makes such libraries in URE, and R, then Python, Ruby, PHP, Perl and Node, load extensions in C. First proof: packages from CRAN with C code.

Tried on 2026-12-24, in both builds: the test program of `tests/browser/dl.test.mjs`, compiled for `linux`, prints the same; R loads an extension that calls R, raises R's errors and passes through R's `longjmp`.

What the trial showed:

- `sdk/libc/dl.c` works with musl nearly as it is. It needs its own store for the libraries' thread-local variables (`ure_thread_library`), as musl has none.
- The program needs all of musl: `--whole-archive` with `libc.a` without `main_argc_argv.o`, `main_void.o` and `cache.o` (which wants a vDSO), `--export-all` (musl is compiled with hidden names), `--export-table --growable-table --allow-multiple-definition --export-if-defined=__c_longjmp`. R grows from 14.2 to 17.0 MB and starts as fast.
- Libraries need `-fvisibility=default -fPIC`, and `usi::module::own_variables` after linking, as `cc` does for WASI: without that the loader stops at `__tls_base`.

Steps, each with its test first:

1. `tests/browser/dl.test.mjs` runs for both targets.
2. `sdk/musl/src/ldso`, `libc-all.a` beside `libc.a`, `-rdynamic` and `-shared` in `linux-cc`, `linux-c++` and `crates/cc`.
3. C++ libraries: libc++ as code for libraries, for musl.
4. R: `dynload.c` calls `dlopen` for what is not R's own; `etc/Makeconf`; a package with C code in `tests/browser/r.test.mjs`; CRAN's most used by hand (rlang, cli, glue, vctrs, stringr, Rcpp).
5. Programs that fork (ADR 0047): the child has to load the same libraries at the same places again. A fork from inside a library's function is an error that says so.
6. `cc` for Linux by default in URE, once nothing is missing any more.
7. Extensions for Ruby, PHP, Perl and Python; Node-API.
