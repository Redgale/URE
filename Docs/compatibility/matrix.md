# Compatibility matrix

Version 0.2.0, 2026-12-17. Levels are those of the master guide, 7.8: 0 unsupported, 1 experimental, 2 adapted, 3 source compatible, 4 artifact compatible, 5 high-fidelity parity. Both builds were tested and behave the same unless noted.

## Programs
| What | Level | Tested with | Limits |
|---|---|---|---|
| WASI Preview 1 command modules | 4 | WebAssembly/wasi-testsuite `de056c6`: **62 of 72 pass** in each build | See below |
| Threads in C, C++ and Python | 3 | `tests/fixtures/threads.c`, `threads.cc` and `python/threads.py` print the same as on Linux, in both builds; CPython's own thread tests (below) | They take turns, so they make nothing faster. Not in browsers without JSPI (Firefox 161). Waiting in a loop without `sched_yield` or a lock hangs. No `pthread_cancel`. Thread-local variables of loaded libraries are shared. More in [ADR 0018](../architecture/decisions/0018-threads.md) |
| WASI threads | 1 in `ure-mt.html`, 0 in `ure.html` | One hand-written test program | No conformance suite run |
| uutils coreutils 0.9.0 (74 commands) | 3 | About ten commands in the browser tests; upstream's own test suite was not run | No modes, owners or links, so `chmod`, `chown` and `ln -s` are absent or fail. `date` and `ls` use today's UTC offset for all dates |
| URE's small shell (`/system/bin/sh`) | 3 | Scripts in `tests/shell` print the same as in `bash --posix` | POSIX shell language without `[[ ]]`, arrays, descriptors above 2 and traps other than `EXIT`. More in [ADR 0009](../architecture/decisions/0009-shell-without-fork.md) |
| GNU Bash 5.3.20 | 3 | Its own test suite: **70 of 86 tests pass** in each build (`node tests/bash/run.mjs`) | No stored permissions, links, named pipes, other locales or loadable builtins. More in [ADR 0016](../architecture/decisions/0016-bash-fork-and-signals.md) |
| Toybox 0.8.15 (grep, sed, awk, find, xargs, tar, gzip, diff, patch, vi and others) | 2 | About 15 commands in Bash's tests and URE's; upstream's tests were not run | Fewer options than the GNU tools. `diff` prints the unified format. `awk`, `diff` and `vi` are unfinished according to their authors |
| WebAssembly components (WASI 0.2+) | 0 | Prototype only | Refused with an explanation |
| Native programs (ELF, PE, Mach-O) | 0, by design | | Refused with an explanation |
| C and C++: Clang 22.1.6, wasi-libc, libc++ | 3 | Multi-file C and C++ projects, exceptions, `setjmp`, `posix_spawn`, pipes, threads, Linux's own interfaces (`epoll`, `eventfd`, `waitid`, `sendfile`, mount tables), libffi (`-lffi`: calls, structures by value, variadic calls, closures); six programs print the same as on Linux | No `fork`. No file change notices (`inotify` fails with `ENOSYS`) or extended attributes. libffi has no raw or Go closures, no complex numbers and no variadic closures, and its functions are lost in a process made by `fork`. Shared libraries: C with `cc -shared` and `dlopen`, not C++. Signal handlers run during system calls. Slow: about 18 s for C++ with many headers; `clang -E -o FILE` can take over a minute. More in [ADR 0007](../architecture/decisions/0007-c-and-cpp.md) and [0010](../architecture/decisions/0010-processes-for-c-and-make.md) |
| GNU make 4.4.1 | 3 | One Makefile project prints the same as on Linux; upstream's tests were not run | `-j` and `--output-sync`: see [ADR 0010](../architecture/decisions/0010-processes-for-c-and-make.md) |
| JavaScript and TypeScript (`js`) | 2 | Six programs in `tests/js` print the same as in Node 26 | Part of Node's API: no network, streams, `zlib`, workers or native addons. Types are not checked. Number loops are about 25 times slower than in Node. More in [ADR 0011](../architecture/decisions/0011-javascript-in-quickjs.md) |
| Python: CPython 3.15.3 | 3 | Its own test suite (`node tests/python/run.mjs`): **309 of 432 test files pass** in `ure.html` and 310 in `ure-mt.html`; 69 test what URE lacks by design and skip themselves, 8 have nothing to run. The 46 and 45 others mostly need hard links, stored permissions, UDP, pseudo-terminals, `preexec_fn` or CPython's C test modules; a few cases each in the thread, signal and socket tests fail for the same reasons. Two programs print the same as on Linux | Threads take turns. No UDP, `preexec_fn`, `ctypes`, `multiprocessing`, `ssl`, `curses`, `tkinter` or `_decimal` in C. More in [ADR 0017](../architecture/decisions/0017-python.md) |
| pip 26.3 | 3 | A project with C code: virtual environment, editable and built installation, its pytest tests; upstream's tests were not run | Installs from files only, as there is no network. Wheels with machine code for other systems, Pyodide's included, are refused with an explanation. Extensions in C++ were not tried |
| Rust 1.83 (`rustc`) | 1 in `ure-mt.html`, 0 in `ure.html` | Programs, a library, tests, errors | Optional third-party build. No cargo, no procedural macros. More in [ADR 0012](../architecture/decisions/0012-rust-compiler.md) |
| Java: OpenJDK 25.0.5.1 with HotSpot Zero (`java`, `javac`, `jar` and 14 other tools) | 3 | OpenJDK's own tests, a part chosen by a written rule (`tests/java/tests.json`, `node tests/java/run.mjs`): **215 of 220 pass** in each build (13 more need other files and are not run); 2 of the others fail on Linux too, 2 take longer than 300 s, as an interpreter (Linux's own takes 87 s and over 300 s), and 1 makes a folder read-only. `tests/browser/java.test.mjs`, in both builds: `java -version`; a program run from its source (records, streams, exceptions, a thread pool, virtual threads, `System.exit`, an uncaught exception) and the starting of programs print the same as Temurin 25.0.5.1 on Linux; `javac`, `jar`, `java -jar` and `javap` on a project, a compile error; deep recursion ends in `StackOverflowError`; a thread that never blocks lets the others run; Ctrl-C runs the shutdown hooks | Optional package (`cargo xtask packages java`). Interpreted only, so about 15 s for a small `javac` run, and threads take turns. No AWT, Swing, printing, JFR, JMX, debugging or agents. Threads have 512 KB stacks at most (`-Xss`), as Java calls also use the browser's own stack. No file permissions or file watching. Processor times read the time since the start. `os.name` is `wasi` |
| Program windows (C, C++, Rust) | 1 | Drawing, keyboard, mouse, resize, close | Pictures only: no GPU, menus, clipboard or sound. [ADR 0008](../architecture/decisions/0008-program-windows.md) |
| Package managers (npm, cargo) | 0 | | `pkg` installs URE's own `.urepkg` files, which are checked for damage but not signed |
| Network | 0 | | The page's security policy forbids it |

### The ten conformance tests that fail
| Tests | Reason |
|---|---|
| `nofollow_errors` `path_exists` `path_link` `path_symlink_trailing_slashes` `readlink` `symlink_create` `symlink_filestat` | Browsers cannot create or see links in a folder |
| `fd_filestat_set` `path_filestat` | Browsers report file times in milliseconds |
| `truncation_rights` | URE does not track per-directory WASI rights; it enforces path grants |

Programs not built by URE also treat a relative path that starts with the name of a top-level directory (`tmp/x`) as absolute (ADR 0001).

## Browsers
| Browser | Files in | `ure.html` from disk | `ure-mt.html` from a server |
|---|---|---|---|
| Chrome 158, Linux | Folder you choose | Works | Works |
| Firefox 161, Linux | Browser storage or memory | Works, memory only | Works, browser storage. The first start takes one to two minutes, as Firefox stores 2,400 files slowly |
| Edge, Opera, Brave, Chrome on Windows and macOS | Folder expected | Not tested | Not tested |
| Safari, mobile browsers | No folder access | Not tested | Not tested |

Chrome tests use a real folder and the released files. The native folder *picker* cannot be automated, so tests drop the folder onto the page instead; both give the page the same kind of handle.

## Known limits
- About 60 programs at once (Chrome's address space); URE stops at 56.
- Files being changed are held in memory, so editing files of several gigabytes will fail.
- Programs may see what other software changes in the folder up to a second late. Files renamed right after they were written reach the folder a moment later, protected by the journal until then.
- Modification times set by programs (`touch -d`) last for the session.
- Unsaved changes are restored after a crash only in the same browser profile and from the same address.
- A folder can be open in one tab at a time. A second browser, or the same folder opened from both a file and a server, is not detected; do not do this.
- Names that browsers refuse (`a:b`, `what?`, `aux.c`, `..x`, names ending in a dot) are stored with other characters in their place, as Cygwin and WSL do. Programs see the real names; other software sees the replacements.
- Locking the keyboard in full screen works only in Chromium browsers. Elsewhere URE says so and only fills the screen.
- The desktop's own apps are trusted code. Programs are limited by the permissions shown in System Monitor.
