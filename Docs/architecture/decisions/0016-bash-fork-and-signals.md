# ADR 0016: GNU Bash, with a real `fork`

Status: accepted, 2026-12-16. Replaces ADR 0009 for scripts and the terminal. Adds to ADR 0001, 0003 and 0010.

**Problem.** Scripts are written for Bash. URE's own shell covers the POSIX language, but not arrays, `[[ ]]`, process substitution, job control and the rest. Bash starts every subshell, pipeline and command with `fork`, which WebAssembly does not have: a program cannot read its own call stack.

**Options**
1. Grow URE's shell. It would stay an imitation, with a limit that every second script finds.
2. Change Bash to run without `fork`. That touches most of `execute_cmd.c`, and subshells would share what they must not share.
3. Give Bash a call stack it can save. Binaryen's Asyncify rewrites a program so that it can leave and re-enter its functions. **Chosen.**

**How `fork` works.** The C library calls `ure_v0.fork` with a free place at the low end of the stack. The runtime makes the program write its call stack there and return, copies its memory without the unused part of the stack, and sends the copy to the kernel. The kernel makes a process with the same descriptors, directory, groups and signal settings, and a new worker gets the copy and re-enters the functions. Only programs prepared with Asyncify can do this. Elsewhere, and inside a signal handler, `fork` returns `ENOSYS`.

**The kernel gained what Unix programs expect around it:** `exec` that keeps the process number, close-on-exec, process groups and the terminal's foreground group, stopping and continuing, `wait` for both, alarms, descriptor limits, `/dev/fd`, `/dev/tty` and other devices, and `/bin` as another name for `/usr/bin`.

**Signals** are handled by the program itself, during its next system call: an answer from the kernel says that one is waiting. A program that computes without any call notices nothing, so Bash also asks in its `QUIT` macro. KILL always works.

**Text tools** are Toybox (0BSD), one program of 1 MB. The GNU versions would add about 15 MB of source that their licence wants next to them. `diff` therefore prints the unified format by default.

**`/bin/sh` is Bash** once the built-in packages are in place. It takes as long to start as URE's own shell. That one stays as `/system/bin/sh`, for the time before and for repairs.

**Measured** in Chrome 158: `fork` 7 ms, starting a program from Bash 17 to 23 ms.

**Tested** with the test suite of Bash 5.3 (`node tests/bash/run.mjs st` or `mt`): 70 of 86 tests give exactly the expected output in each build. The others:

| Tests | Reason |
|---|---|
| `errors` `execscript` `glob-test` `posix2` `redir` `type` | Permissions are not stored |
| `globstar` `rsh` `test` | No links (`test` also needs permissions and named pipes) |
| `builtins` `read` | No named pipes. `read` also waits for 1 ms and less |
| `cond` | Regular expressions without `[[=a=]]` and `[[.a.]]` |
| `printf` `intl` | No time zone names, no other locales |
| `glob-bracket` | Needs loadable builtins |
| `invocation` | `bash ls` reads the small file that stands for `ls`, and does not see that it is a program |

`execscript`, `glob-test`, `intl`, `printf` and `test` also fail with the same Bash run on this computer itself, so part of their differences comes from the expected files.

**Limits**
- No stored permissions, links or named pipes. A file counts as executable when it is a WebAssembly program or starts with `#!`. `chmod` changes nothing.
- Programs compiled inside URE cannot `fork`, because `cc` does not run Asyncify. `posix_spawn`, `system`, `popen` and `exec` work.
- One locale, C.UTF-8. No `[[=a=]]` or `[[.a.]]` in regular expressions. No loadable builtins and no `/dev/tcp`.
- Waits shorter than a few milliseconds (`read -t 0.001`) can end early.
- Building needs a Linux machine on x86-64, for the pinned Binaryen.
