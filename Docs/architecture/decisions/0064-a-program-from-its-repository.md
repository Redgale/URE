# ADR 0064: A desktop program from its repository to its window

Status: accepted, 2026-12-25. Builds on ADR 0055 and 0057 (shared libraries), 0059 (`cc`) and 0063 (GTK).

**Problem.** URE's goal is that a Linux program is taken as it is: `git clone`, its own build files, its window, all inside URE. Geany, an editor in C and C++ with GTK 3, is the test. It has 372 build steps, a shared library, nine plugins that are loaded while it runs, and it starts compilers and terminals itself.

**Result.** Its source is unchanged. It is built with

    pip install meson
    meson setup building -Dvte=false -Dc_std=gnu11 -Dcpp_args=-DPTRDIFF_DOESNT_ALIAS_INT
    ninja -C building && meson install -C building

and needs the packages `x11`, `gtk`, `gettext`, `git` and `cmake` (for Ninja). VTE, a terminal inside Geany, is a library that URE does not have. `gnu11` instead of `c11` is needed with musl, where Geany's build files define `_GNU_SOURCE` only for glibc. The third is a switch of its editing component Scintilla for systems on which `ptrdiff_t` is a `long` as large as an `int`, as in WebAssembly.

**What had to change in URE**
- **Lists of headers** (`-MD -MF`). Clang writes them word by word, 2,800 pieces for a file with GTK's headers, and each went to the kernel. Files that a compiler has begun to write are now gathered like its standard output (`URE_GATHER`, ADR 0059). Sixteen files compiled at once: 7 s instead of 42 s.
- **Times of files** are the same after a restart (ADR 0041). Ninja built everything again in the next session.
- **`/dev`, `/proc` and `/sys`** are given to WASI programs that do not know URE, such as Clang. They are in no folder on the disk, so `-MF /dev/null`, which many `configure` scripts use, had failed.
- **Calls through pointers of another type** (ADR 0044) work in shared libraries as in programs. Nobody knows what a library will be given, so in it every call through a pointer looks at what it finds. The same holds for programs that are linked with shared libraries.
- **The libraries of the packages `x11` and `gtk`** are compiled with `-fPIC`, so that shared libraries can contain them. Geany's library contains GTK, and its plugins find GTK there.
- **`xterm`** is a command of URE's own (`crates/xterm`), also under Debian's name `x-terminal-emulator`. It opens a terminal's window on the desktop (`Req::Terminal`), runs the command there and waits until the window is closed. The command has the working directory, the environment and the grants of the program that asked, not those of the desktop's shell. It understands `-e`, `-T`, `-title`, `-n` and `-hold`; options about looks are accepted and do nothing.

**Tested.** `tests/browser/geany.test.mjs` does all of this in a new folder, in both builds. The commit and Meson come from a server on the same computer, so that the test does not depend on others. It then types into a file, saves it, compiles it (F9), runs it (F5), loads a plugin and quits. `tests/browser/dl.test.mjs` has the calls between libraries and programs, `tests/browser/desktop.test.mjs` has `xterm`.

**Limits.** If the disk is full, a compiler may not notice that its list of headers is incomplete. When `xterm` itself is killed, its window stays. Geany 2.1.0, the last release, does not compile for WebAssembly: its Scintilla confuses `long` and `int`, which was corrected afterwards, so the test uses a later commit.

**Alternatives.** Making `ptrdiff_t` an `int`, as on other 32-bit Linux systems, would have helped Scintilla without a switch. But it changes the names of C++ functions, so every library would have to be built again, and Clang has no option for it.
