# ADR 0032: Programs are built for Linux, with musl and Linux's system calls

Status: accepted, 2026-12-21. Being built in the steps of `Docs/plans/2026-12-21-linux.md`; what works is in the compatibility matrix.

**Problem.** The user wants to take a program written for Linux, compile it in URE and run it, with every question it asks of the system answered as a real system would. C programs were compiled for WASI with wasi-libc (ADR 0007). They do not see `__linux__`, so they take the path for unknown systems; error numbers, open flags and structures are WASI's; and 311 public functions and 72 headers of a Linux C library are missing. URE has added such pieces one by one (`sdk/libc`), which has no end.

**Measured**, on fastfetch 2.72.0, unmodified, 242 C files:

| Built with | Files that do not compile |
|---|---|
| wasi-libc and URE's additions, `__linux__` defined, Linux 6.18's headers | 18, for want of netlink, `O_PATH`, control messages, `syscall()`, `utmp.h`, and because WASI's `ioctl` numbers clash with Linux's |
| musl 1.2.6 as below | 0, and it links |

Without the kernel's headers its configuration stops at once.

**Decision.**

- **The C library is upstream musl** (1.2.6, pinned), unmodified, with an added processor `wasm32` (`sdk/musl`): the folder `arch/wasm32`, and C in place of the assembly that musl has per processor. It is derived from musl's 32-bit RISC-V, the youngest 32-bit port: 32-bit `long`, 64-bit time, 128-bit `long double`, the generic numbers of system calls. Programs see `__linux__`, `__unix__` and `__wasm32__`.
- **The kernel's headers for programs** come from Linux 6.18 (pinned), made by its own `make headers`.
- **A program asks URE through Linux's system calls**: one import, `linux.syscall(number, six arguments)`, returning a result or a negative Linux error number. The runtime translates (`crates/runtime/src/linux.rs`), once for all programs, so a program does not have to be built again when URE learns more. A call that URE does not have returns `ENOSYS`, as an older Linux would, and programs handle that.
- What belongs to the process's own memory stays in it: pages (`mmap` in units of 4 KB), the table of signal handlers, futexes. A fork copies it and an exec forgets it.
- **A child that borrows memory** (`vfork`, and `posix_spawn`, for which musl uses `clone(CLONE_VM|CLONE_VFORK)`) runs its function in place, while the kernel counts its calls as the child's. This needs no copy of the stack.
- **The kernel answers what Linux answers**: `/proc`, `/sys`, `/dev`, sockets including netlink, terminals. Answers are true: what the browser tells about the machine, what URE is, or an error. Nothing is invented to please a program.
- **"Kernel modules"** are drivers in URE's kernel behind the same interfaces (a device file, a file system, a socket family). Linux's own `.ko` files are machine code for one processor and one kernel; they cannot be loaded.
- **Windows** come through a display server that speaks X11 on `/tmp/.X11-unix/X0`, so that Xlib, XCB, SDL, GTK and Qt work as they are, without imitations of each. That is a decision of its own, when it is built.

Programs for WASI go on working on the same kernel: Java, Python, Bash and the rest move when there is a reason. C++ and loaded libraries (ADR 0055) work for Linux as well; until `cc` builds for it without being asked, `--target=wasm32-linux-musl` asks for Linux.

**Children.** WebAssembly cannot copy a running stack, so a child that shares the memory (`posix_spawn`, `vfork`) runs at once, on the stack of the thread that made it. The kernel gives it its own number, descriptors, directory and signals from the start (`Req::Borrow`), and the thread's calls carry the child's number (`Req::As`) until it runs a program or ends; then the thread goes on as the parent, by `longjmp`. `fork` works the same way, and the memory is afterwards put back as it was. This fits the usual use, to start another program. A child that waits for its parent, or returns from the function that called `fork`, needs a program built for a real fork (Asyncify, ADR 0014), which `cc` does not offer for Linux programs yet. `fork` and `vfork` are macros in `<unistd.h>` for this reason.

**C++** (2026-12-22). `cargo xtask linux-cc` builds libc++, libc++abi and libunwind 22.1.0 on this musl, with WebAssembly's exceptions, for programs that are compiled on the building computer. URE's own `c++` does not have it yet. Constructors run from `crt1` (`__libc_start_init`) through `__wasm_call_ctors`, so a program without them carries nothing.

**Signals and threads.** Each thread has its own signal mask, as on Linux (`sdk/musl/src/ure/signal.c`). The kernel is told what *all* threads block. A signal for the process goes to the first thread that does not block it; one for a thread (`pthread_kill`, `pthread_cancel`) interrupts exactly that thread, also in a call that waits in the kernel (`Req::Keyed`, `Req::Interrupt`). Handlers run at the thread's next system call. While a thread speaks for a child that borrows the memory, the child has a table of handlers and a mask of its own, and the other threads keep the parent's; otherwise what another thread blocks at that moment would count for the child, and a `SIGCHLD` could get lost. A handler that runs while no thread has its turn (`crates/runtime/src/threads.js`, `aside`) holds the turn itself, so a handler that waits does not let a thread start before its time. Threads take turns and none is stopped in the middle of its own work, so a thread that computes for ever without a system call cannot be cancelled and keeps the others from running. Signals 32 to 64 reach only the program itself, and several of one kind count once.

**Where musl and glibc differ** (2026-12-24), programs written on Linux often expect glibc's way. These files of musl are replaced so far: `iconv` (a character that the other set lacks is `EILSEQ` and not `*`; `//TRANSLIT`, `//IGNORE`; the mark at the start of UTF-16 and UTF-32), `fopen` and `fdopen` (a file opened with `a` begins at its end for `ftell`), regular expressions, time zones, and what concerns threads. Each has a fixture whose output was made on Linux (`convert.c`, `append.c`).

**Tested** with musl's own tests as well (`node tests/musl/run.mjs st` or `mt`), which are compiled on the building computer with URE's C library and run in URE. The runner lists what fails and why, and reports anything else as new.

**What the system says of itself.** `/proc`, `/sys/devices/system/cpu`, `/etc/os-release`, `sysinfo`, `statfs`, `getrusage` and the like say only what URE knows. The browser tells the number of processors, its own name, and the memory in rounded steps; where it does not tell the memory, programs hear 4 GiB, which is what one of them can have. The memory in use is that of URE's programs. The size of the file system is how much the browser lets URE store, also when the files are in a folder on the disk, whose size no page can learn. The kernel measures how long a program computes as the time in which none of its calls waits for an answer; the loads and `/proc/stat` follow from that, with equal shares for the processors. A program with several threads is told too little, since a call of one of them hides that another computes. In `/proc/cpuinfo`, whose form is every architecture's own, the name comes before the number.

**Watching files.** `inotify` reports what programs in URE do, and what others change in the folder, where the browser tells it (`FileSystemObserver`).

**Sockets.** Netlink answers for the one interface there is, `lo`. Sockets with a path carry streams and datagrams, and descriptors (`SCM_RIGHTS`). `SO_REUSEPORT` shares a port, and IPv4 and IPv6 can use one side by side (`IPV6_V6ONLY`).

**Rights.** Programs run as an ordinary user. What only root may do is `EPERM`. Limits (`setrlimit`) are kept by the kernel and hold for the programs that are started later.

**Event loops.** `epoll`, `timerfd` and `signalfd` are descriptors in URE's kernel, not a layer in the C library as for WASI, so children inherit them and they can contain each other.

**Limits.** URE runs programs compiled for WebAssembly from their source. It does not run Linux's x86 or ARM binaries: that would need an emulated processor, which this project rules out. Inline assembly, code made at run time and page protection do not exist in WebAssembly. Memory cannot be shared between processes. There is one user, who owns everything; modes, named pipes, hard links and set times work ([ADR 0041](0041-what-the-browser-does-not-store.md)), and so do symbolic links ([ADR 0037](0037-symbolic-links.md)). `dlopen` is missing.

**Alternatives.**

- Going on with additions to wasi-libc: the table above, and no end to it.
- WALI (a thin Linux interface for WebAssembly, with a port of musl and the target `wasm32-wali-linux-musl`): the same idea, made for engines on a Linux host. Its `long` has 64 bits while pointers have 32, so programs that take the two for the same size break, and it would tie URE to an interface that is still changing. Its maintainer proposed a `wasm32` for upstream musl in April 2026; if musl takes one, `arch/wasm32` here should follow it.
- Emscripten's musl: its system calls end in JavaScript of its own, not in a kernel with processes.
- Emulating a processor to run Linux itself: ruled out, and slow.
- A stand-in for Qt or GTK: each program would use some part it lacks. With X11 underneath, the real ones can be built.
