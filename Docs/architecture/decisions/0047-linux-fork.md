# ADR 0047: A true `fork` for Linux programs that are prepared for it

Status: accepted, 2026-12-23; replaced for Linux programs by ADR 0058. Adds to ADR 0016 and 0032.

**Problem.** `fork` in a Linux program lets the child run in the parent's memory and on its stack, until it starts another program or ends (ADR 0032). That serves most programs. Perl, and other languages with `fork` of their own, need more: their child leaves the functions in which `fork` was called, talks with its parent while both run, and ends by a jump to where the interpreter began. In URE such a child crashed.

**Options**
1. Change each interpreter, so that a child ends without leaving. It would still run before its parent and not beside it.
2. Asyncify for every Linux program. It makes them about a quarter larger and 40 % slower, for something that few use. Clang in URE could not do it: Binaryen is not in URE.
3. Asyncify for the programs that need it. **Chosen.**

**How it works.** `cargo xtask linux-cc-forks` prints the path of a compiler like `linux-cc`. It differs in three ways:
- It links `__ure_true_fork` (`sdk/musl/src/ure/fork.c`), which `fork` uses where it is there. Without it, or if URE says that it is not possible now (in a signal handler), the child borrows the memory as before.
- It runs Asyncify on the program, as for Bash. The runtime copies the memory, and what it knows itself about the process: how far folders were read, and the options of sockets.
- It uses WebAssembly's older exceptions, also in a C library of its own, because Asyncify does not know the new ones, and a program cannot have both.

The functions that make calls through pointers of another type work (ADR 0032) are added after Asyncify. They only pass a call on, so leaving them and calling them again is the same as with the call that they stand for.

**Also found.** `fork` ran the handlers of `pthread_atfork` for the parent in the child, and the other way round.

**Limits.** `mmap` with `MAP_SHARED` and no file is not shared after `fork`. In a program with threads the child has only the one that called, as on Linux. `cc` inside URE cannot build such programs.

**Libraries.** A child has those that its parent loaded (ADR 0056).

**Tested.** `tests/fixtures/linux/forks.c` prints the same as on Linux, in both builds: children that return from the function that called `fork`, from 50 calls deep and from `main`; that answer their parent through pipes; that jump away; children of children; what each has for itself; a program with threads, whose first or another thread calls `fork`. It also runs built as Ruby is, with the browser's frames on its own stack (`xtask frames`).

**Changed 2026-12-23.** Threads: the child's C library forgets the others and frees their locks as musl's does, and the runtime goes on with whichever thread called.
