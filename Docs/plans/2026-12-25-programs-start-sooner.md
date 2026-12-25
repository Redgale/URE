# Programs start sooner

**Why.** `configure` of ncurses starts about 5,000 programs. Nothing it does is slow by itself; each start costs 12 ms. The same holds for `make` and shell scripts.

**Where the time goes** (`true` from Bash, multithreaded build, after the first two steps below): Bash's fork 3.4 ms, the copy getting ready 2.5 ms, exec 0.9 ms, the new worker and the program 4.8 ms, Bash hearing of it 2 ms.

**Done**
1. Four workers are ready with the runtime loaded. A program begins with what it would ask first (`usi::Begin`).
2. Nobody waits for the kernel to hear how signals are set, or that a known descriptor was closed or put in place (`Req::Told`).

**Next: Bash without the copy.** The copy that Bash makes lives for 5 ms, sets signals, pipes and redirections, and starts a program. It can do that in Bash's own worker, as the children of Linux programs do that were not prepared for `fork` (`Req::Borrow`, `Req::As`, `sdk/musl/src/ure/borrow.c`).

- In `execute_disk_command`, before `make_child`: take a copy of the memory in the runtime and a child from the kernel. Go through `make_child` as the child (`fork` answers 0), up to `execve` or `_Exit`. Those jump back to where it began. Put the memory back and go through `make_child` once more as the parent (`fork` answers with the child's number).
- Not with job control: there the child waits for its parent. So this is for scripts, where it counts.
- Not where the child could wait for something that only the parent brings: in a pipeline or in the background, redirections other than `2>&1` and to `/dev/null` keep the true fork, as opening a named pipe waits.
- A pipeline forks before it looks at the words. Where the first word names a program and no word has `$` or a backquote, it can leave the fork to `execute_disk_command`.

**Tests first:** the same scripts print the same with and without: failing `exec`, a missing program, failed redirections, `trap`, `ulimit`, Ctrl-C while such a child opens a named pipe, open buffers of standard output, `$!`, `wait`, `PIPESTATUS`. Bash's own test suite: no test fewer than now, in both builds.
