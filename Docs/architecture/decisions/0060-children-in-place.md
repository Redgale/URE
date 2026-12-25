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

**Substitutions.** `$(program …)` starts its program the same way, if the text is one plain command. Aliases and traps keep the true fork.

**What else made a start slow**, found with the same measurements:
- The child asked the kernel about 20 small things, each with a wait. It now has a copy of what the runtime knows of Bash (`Ahead::child`), and what it saw of files goes back to Bash.
- The runtime knows which descriptors are open and which stay behind at an `exec`, and answers for them.
- The kernel opened the program's file and read its first bytes at each start, twice for `sed` and others that are names in one large program. The browser answers such questions from another process, in up to 4 ms while it is busy. The kernel now remembers what kind of program a file is while its time and size stay the same.
- Ready workers are replaced one at a time, not all at once.

**Measured** in Chrome, in milliseconds. Before is the state after the first changes of the same day (four ready workers, ADR 0039):

| | multithreaded | single-threaded |
|---|---|---|
| `true` | 12 → 6.5 | 13.5 → 7.3 |
| `cat \| sed` | 20 → 10 | 22 → 12 |
| `cat \| sed \| grep \| cat` | 40 → 22 | 38 → 19 |
| `x=$(sed … f)` | 17.5 → 9 | 20 → 12 |

The four-part pipeline takes 22 or 28 ms depending on what the script did before. Why is not known. More ready workers do not change it.

**Tested** by `tests/browser/children.test.mjs`: a script about programs, pipes, redirections and signals prints exactly what GNU Bash 5.3 prints on Linux. Bash's own test suite gives the same 80 of 86 as before, in both builds.

`configure` of ncurses 6.5 took 100 s before that day's changes and takes about 81 s now; `config.status` went from 15 to 10 s.
