# ADR 0009: Our own POSIX shell, without `fork`

Status: replaced by [ADR 0016](0016-bash-fork-and-signals.md) for the terminal and `/bin/sh`; accepted, 2026-12-16.

**Problem.** Scripts and build tools expect `sh`. Existing shells (dash, bash, BusyBox) are built around `fork`, which copies a running process. WebAssembly offers no way to do that.

**Decision.** `crates/sh` implements the POSIX shell language itself, in Rust. Where other shells fork:

- `( )`, `$( )` and the last part of a pipeline run inside the shell, and its variables, functions, options and directory are restored afterwards. Output of `$( )` goes through a nameless file in `/tmp`, because a pipe that only the waiting shell reads would block at 64 KB.
- Shell code in the middle of a pipeline, or behind `&`, runs in a second `sh` that receives the state. This also protects the interactive shell from SIGPIPE (`help | true`).
- The kernel counts Ctrl-C presses, so that a loop of builtins can be interrupted as well.

`#!/bin/sh` and `#!/usr/bin/env NAME` work, although a URE folder has no `/bin`: the kernel looks in `/system/bin` and `PATH`.

**Evidence.** `tests/shell/*.sh` must print the same as GNU bash 5.3 in POSIX mode, in both builds.

**Not supported**, and reported as errors where they can be recognised: `[[ ]]`, arrays, `${x/a/b}` and `${x:1:2}`, descriptors above 2, traps other than `EXIT`. Without an error, because they have another meaning in POSIX: `{a,b}` stays as it is. Not present: aliases, `select`, `umask`, `ulimit`. A pattern may not contain a bracket class such as `[[:alpha:]]`. Functions can call each other 200 levels deep.

**Alternatives.** Emulating `fork` by copying memory with Asyncify (large, slow, and impossible for programs that are not built for it); `brush` (a bash-compatible shell in Rust, but built on an async runtime and Unix process handling that WASI lacks).
