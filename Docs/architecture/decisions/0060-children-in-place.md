# ADR 0060: Bash starts programs without a copy of itself

Status: accepted, 2026-12-25. Adds to ADR 0016, 0039 and 0058.

**Problem.** `configure` and `make` start thousands of small programs. For each one Bash forked: its call stack was written down, its memory copied, a worker started and the stack entered again. The copy then lived for a few milliseconds, set descriptors and signals, and gave way to the program.

**Decision.** Where a child of Bash only starts a program, it runs in Bash's own worker and memory, but as a process of its own for the kernel. The kernel had this already for Linux programs that cannot be left in the middle (`Req::Borrow`, `Req::As`). When the child has started its program, or ends, the runtime puts the memory back and Bash goes on from where the child began, now as the parent. The changes are in `sdk/bash/ure.patch`; the runtime offers `ure_v0.borrow`.

The memory is put back to a moment when `make_child` holds signals back already. So Bash notes beforehand which ones it held back until then; otherwise it would keep TERM, INT and CHLD waiting for good.

The free part of the stack is not kept. Memory cannot shrink, so Bash makes room before the child begins. Otherwise each child could add some.

**What keeps the true fork**
- Interactive shells with job control, where the child waits for its parent.
- Subshells, command substitutions, functions, builtins, and commands that do not exist.
- Words and redirections with command substitution, arithmetic, `${x:?}` and the like, and any variable under `set -u`. These can leave for the shell's main loop or start programs themselves.
- In pipelines and in the background also: `set -x`, `failglob`, assignments before the command, and redirections to anything but `/dev/null` or another descriptor. Opening a named pipe waits, and only the parent might bring the other side.

A script without `#!` is run by a new Bash instead of the copy.

**Measured** in Chrome, milliseconds, before (after ADR 0039's changes of the same day) and after:

| | multithreaded | single-threaded |
|---|---|---|
| `true` | 12 → 8 | 13.5 → 10 |
| `cat \| sed` | 20 → 13 | 22 → 16 |
| `cat \| sed \| grep \| cat` | 40 → 25 | 38 → 28 |

**Tested** by `tests/browser/children.test.mjs`: a script about programs, pipes, redirections and signals prints exactly what GNU Bash 5.3 prints on Linux. Bash's own test suite gives the same 80 of 86 as before, in both builds.

`configure` of ncurses 6.5 took 100 s before that day's changes and takes about 81 s now; `config.status` went from 15 to 10 s.
