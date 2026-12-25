# ADR 0058: A true `fork` for every Linux program, without Binaryen

Status: accepted, 2026-12-24. Replaces the choice of ADR 0047 for Linux programs. Bash and toybox still use Binaryen's Asyncify.

## Context

ADR 0047 gave a true `fork` to programs that Binaryen had prepared on the developer's computer. Programs compiled in URE had none: their children borrowed the parent's memory, so a child that waited for its parent hung, and one that returned from the function that called `fork` crashed. Asyncify also costs speed, because it takes any call through a pointer for one that may lead to `fork`, and it does not know the exceptions that WebAssembly has now.

## Decision

- **A pass of our own**, `casts::forkable` (`crates/casts/src/fork.rs`), runs after linking: in `cc` inside URE, and in `xtask linux-cc` for what is compiled beforehand. Its interface to the runtime is Asyncify's, so `prelude.js` only learned to ask about held exceptions.
- **Only functions from which a call can reach `fork` change.** Calls through pointers lead to the functions of that type, or of the types that may stand in for it (ADR 0044), whose address is taken. A program that never calls `fork` stays as it is.
- **How a function is left and entered again.** What waits on WebAssembly's stack during such a call is kept in variables. After the call the function looks whether the program is being left, writes its variables to memory and returns. Entered again, it reads them, skips to the same call and makes it. Whatever lies between two such calls is skipped with one test.
- **Exceptions**: a call may throw after it was entered again; the handlers know. A caught exception cannot go into another process, so where a function holds one that it still needs, it notes its place on the stack. `fork` below that lets the child borrow the memory, as it does below functions of libraries and in signal handlers.
- **Perl, PHP and Ruby are built with it.** Ruby's collector finds its values on the stack by `casts::spill` (ADR 0056), which now works on programs too. The compiler `linux-cc-forks`, with a C library of its own for the older exceptions, is gone.

## Speed

Against the builds of ADR 0047, in Chrome, multithreaded build, seconds after warming up (lower is better). PHP and Ruby: two runs of each package in turn. Perl: one run of each.

| | Before | Now |
|---|---|---|
| PHP: a million method calls | 0.15 | 0.12 |
| PHP: sorting 200,000 numbers twice | 0.74-0.83 | 0.66-0.77 |
| PHP: plain loop, 5 forks | 0.21, 0.29 | 0.20, 0.29 |
| Perl: regular expressions | 0.36 | 0.32-0.33 |
| Ruby: `while` | 0.27 | 0.30 |
| Ruby: sorting with blocks | 2.41-2.53 | 2.58-2.72 |
| Ruby: hashes, calls, collector, forks, start | | the same |

Ruby's loops are about 10 % slower and its sorting about 5 %; why is not known yet. The packages are larger: PHP 13.2 MB instead of 12.0, Ruby 15.1 instead of 14.1.

PHP and Ruby go through Binaryen's ordinary optimizer after linking (`xtask optimize`). That showed that LLD declares `__tls_base` a constant, although the runtime sets it for each thread: the optimizer put in the first thread's address everywhere, and a program with threads hung in `fork`. The compilers now declare it a variable.

## Found on the way

In a child that a thread had made, a further `fork` lost all global variables and much of the heap: the runtime copies the memory without the unused part of the first stack, and took the stack pointer of the child's only thread, whose stack is on the heap, for the end of that part. It happened with Asyncify too. Now the first stack stays as it was when the thread forked (`kept` in `prelude.js`).

## Limits

- As before: with threads, the child has only the one that called; `mmap` with `MAP_SHARED` and no file is not shared afterwards.
- A child that only starts a program costs more than one that borrows: the memory is copied. `posix_spawn`, `system`, `popen` and `vfork` still borrow.
- Programs that contain the older kind of exceptions, or blocks that take values, are left as they are, and `cc` says so. Clang in URE makes neither.

## Tested

`crates/casts/tests/fork.rs` runs small modules in Node, which plays the runtime's part: values that wait on the stack, loops, branches that carry values, both arms of conditions, calls through pointers, exceptions of both processes, and held exceptions. `tests/fixtures/linux/forks.c` compiled in URE, with and without optimization, prints the same as on Linux in both builds.

## Rejected

- Binaryen in URE: several megabytes more to download, and slower programs.
- Preparing programs only on request: nobody writes that into a Makefile.
