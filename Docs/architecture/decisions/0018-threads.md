# ADR 0018: Threads that take turns

Status: accepted, 2026-12-17.

**Problem.** Programs expect threads: Python's `threading`, `asyncio` and `concurrent.futures`, C and C++ programs, and later a Java virtual machine. WASI's own threads need a shared memory, which a page only gets from a server that sends isolation headers. `ure.html` opens from disk and has none. A program with shared memory also cannot load libraries, and would need a second copy of the C library, the C++ library and every package.

**Decision.** Threads of one program take turns on one worker. Each has its own stack, which the browser suspends with JSPI, as it already does for system calls. A thread runs until it waits: for a lock, another thread, time, input, or a program. Then the next one runs (`crates/runtime/src/threads.js`). This is how Python's threads behave anyway, because of its global lock.

- `sdk/libc/threads.c` provides POSIX and C11 threads, mutexes, conditions, read-write locks, barriers, semaphores and keys. They replace the C library's stubs. No thread is interrupted between two instructions, so they need no atomic operations.
- Thread-local variables are real. Compiled with `-matomics`, code finds them relative to `__tls_base`. The linker makes that a constant in programs without shared memory. URE turns it into a variable when it loads a program (`crates/usi/src/module.rs`), and sets it at each turn.
- C++ threads, futures and exceptions work on top of that. LLVM's record of where an exception lands had to become thread-local, so URE compiles that one file itself.
- Calls that are short, such as opening a file, do not give the turn away. Writing does only after 10 ms, so that lines printed by several threads stay whole.
- Signal handlers run on the stack of the thread whose call returned. A first thread that waits for others still hears about signals. Its wait then goes on with the same deadline, as on Linux: Python relies on that deadline to get its lock back from a busy thread.
- A thread whose 5 ms are over gives its turn away when it unlocks a mutex. Otherwise one that locks it again at once would keep it for ever, because the others never run in the moment between.
- In a library that a program loads, the linker gives thread-local variables a wrong place. `cc` makes the place a variable in the finished library, and `dlopen` corrects it.
- `ure-mt.html` normally blocks in system calls, which is a little faster. A program that starts a thread switches to suspending.

**Price.** Threads never run at the same time, so they make nothing faster. A thread that computes without any system call keeps the others waiting; Python offers its turn every 4,096 loops, or sooner if it makes calls. Programs that wait by looping until a variable changes hang, unless the loop calls `sched_yield` or sleeps. Browsers without JSPI (Firefox 161) cannot start threads: `pthread_create` fails with `EAGAIN`. Thread-local variables inside shared libraries are shared by all threads.

**Alternatives.** Shared memory and one worker per thread: true parallelism, but only in `ure-mt.html`, and not with libraries that programs load. WASI-threads programs still run that way there. Asyncify: works without JSPI, but makes all code larger and slower.
