# ADR 0017: CPython from its own source, and libraries that programs load

Status: accepted, 2026-12-17. Adds Python to the packages of ADR 0015.

**Problem.** Python in a browser usually means Pyodide. It brings its own file system, its own JavaScript layer and its own binary interface, so its programs would live beside URE's processes: no pipes to other commands, no signals, no entry in System Monitor, and files that other programs do not see.

**Decision.**
- CPython 3.15.3 is built from python.org's source for WASI with URE's C library (`crates/xtask/src/python.rs`). It is an ordinary program. All downloads are pinned by hash; the changes are in `sdk/python/ure.patch`.
- It is in the HTML file like the compilers, with pip, zlib, bzip2, xz and SQLite, and the wheels that building packages asks for: setuptools, wheel, flit-core, hatchling, poetry-core and what they need, and pytest.
- The name of the platform stays CPython's own, `wasi-0.0.0-wasm32`. Wheels with C code that are built here are therefore called `…-cp315-cp315-wasi_0_0_0_wasm32.whl`.

**What URE had to learn.**
- *Loading libraries.* `cc -shared` makes a library in the format of LLVM's dynamic linking, and `dlopen` loads it (`crates/runtime/src/dl.js`). A program that loads libraries contains the whole C library and shares it with them (`cc -rdynamic`). Libraries stay loaded. Files for Linux are refused with an explanation.
- *Running out of stack.* Python compares the address of a variable with a limit. In WebAssembly most functions keep nothing in memory, so that address hardly moves, and the browser ended Python without an error it could catch. A step after linking (`crates/xtask/src/stack.rs`) lets each function that can recurse also move the stack pointer by about the size of its frame in the browser. Endless recursion is a `RecursionError` again.
- *Starting programs.* `subprocess` uses `posix_spawn`, not `fork`, which would cost a copy of all memory and a slower Python.
- *Signals.* The interpreter asks for them every 16 loops, so Ctrl-C ends `while True: pass`.
- *Connections and memory maps.* Sockets between programs of one URE (`AF_UNIX`, and `localhost`), and `mmap` as a copy that is written back.

**pip** works from files. The page may not use the network, so `pip install NAME` finds the bundled wheels and those in folders given with `--find-links`. URE's patch to pip (`sdk/python/pip.patch`) only adds explanations: what to download where, and why a wheel for Linux cannot work. pip itself runs from one archive that includes its compiled code, which saves 500 files at URE's first start and a second at every start of pip.

**Threads** came afterwards ([ADR 0018](0018-threads.md)), and with them `asyncio`'s subprocesses, `concurrent.futures` and sub-interpreters.

**Limits.** Threads take turns, so they make nothing faster, and browsers without JSPI have none. No UDP. No `preexec_fn`, `ctypes`, `multiprocessing`, `ssl`, `curses` or `tkinter`. Ready-made wheels for Pyodide, such as NumPy's, use another binary interface and are refused. Error numbers are WASI's (`ENOENT` is 44); their names and texts are the usual ones.

**Alternatives.** Pyodide (above). The standard library in one archive: 600 files fewer to set up, but programs that import much start in 1.6 seconds instead of 0.6. `fork` through Asyncify as in Bash (ADR 0016): everything in Python would be slower for the sake of `preexec_fn` and `os.fork`.
