# ADR 0010: Processes for C programs, and GNU make

Status: accepted, 2026-12-16.

**Problem.** wasi-libc has no processes, signal sets, temporary files or users, so C programs that start others do not compile. `make` is one of them, and most C projects need it.

**Decision.** `sdk/libc` adds the missing parts as `libure.a` and as headers that include the C library's own (`#include_next`). `cc` uses both by default. The parts are `posix_spawn`, `wait`/`waitpid`, `popen`, `system`, `exec*`, `pipe`, `dup`/`dup2`, `kill`, `getpid`, signal sets and `sigaction`, `mkstemp`/`tmpfile`, `getpwuid`, `access`, `chmod`, and a `main` with the environment as third argument. They use six new functions of the import module `ure_v0`.

`make` is GNU make 4.4.1 with a pinned configuration and one changed line (`sdk/make`). It is a package of its own, because its licence (GPL-3.0-or-later) differs from the rest. The package contains the complete source and the build steps, as the licence asks. Nothing of URE is linked into it except `libure.a`, whose licence permits that.

**Differences from Linux**

- Changed by [ADR 0016](0016-bash-fork-and-signals.md): `exec` now keeps the process number, and signal handlers work. Before: no `fork`. `exec` starts the program, waits, and ends with its code, so the process number changes.
- Only descriptors 0, 1 and 2 are passed on. `make -j` works, but a `make` inside `make` does not share the number of jobs, and `--output-sync` is off.
- Signal handlers run only for signals that a program sends to itself. Ctrl-C ends `make` at once, so it does not delete a half-written target.
- There are no permission bits: `chmod` succeeds without effect, and whatever exists counts as executable.
- `/bin/sh` and `/usr/bin/env` are other names for the programs in `/system/bin`.

**Evidence.** `tests/fixtures/{processes,posix}.c` and a Makefile project print the same on Linux (GNU make 4.4.1 there too) and in URE, in both builds.
