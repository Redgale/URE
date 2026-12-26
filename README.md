# URE — Universal Runtime Environment

A desktop environment in one HTML file. It runs WebAssembly programs as real processes, with a shell, a window manager and a file system, and keeps everything in a folder you choose. Everything runs in the browser. Only the network connections that programs make leave the computer, through a server that you can change or turn off.

## Use it
Try it at **[ure-gamma.vercel.app](https://ure-gamma.vercel.app)** (about 55 MB), or download the HTML files and packages from the [releases](https://github.com/Redgale/URE/releases).

Open **`ure.html`** in Chrome or Edge (double-click works) and choose an empty folder. URE installs itself there, and opening the file again continues where you were.

| | `ure.html` | `ure-mt.html` |
|---|---|---|
| Build | Single-threaded; the threads of C, C++ and Python programs take turns | Multithreaded: also shared memory and WASI threads |
| Open from | Disk, or any server | A server with isolation headers: `cargo xtask serve` |

In Firefox, which cannot open folders, URE keeps files in the browser's storage (from a server) or in memory (from disk). Settings has ZIP export and import.

The button next to **URE** on the taskbar turns on full screen. In Chrome and Edge it also locks the keyboard, so keys such as Ctrl+W, Ctrl+T and Alt+Tab go to URE; hold Esc to leave.

Try in the terminal: `help`, `ls /usr/bin /system/bin`, `seq 1 1000 | sort -rn | head`, or copy a `wasm32-wasip1` program into the folder and run it.

## What to expect
The packages named below that are not inside the HTML file (`….urepkg`) are in the [releases](https://github.com/Redgale/URE/releases), except Rust's; `cargo xtask packages <name>` builds them.

URE has a desktop with files and shortcuts, a file manager, a text editor, an image viewer, a System Monitor and Settings. Its terminal runs GNU Bash with job control, GNU's own tools (coreutils, `grep`, `sed`, `awk`, `find`, `diff`, `tar`, `gzip`, `patch`), `xz` and `bzip2`, the editor `nano` and the pager `less`, about 45 more such as `ps`, `top` and `vi` (Toybox), and these languages:

| Language | Commands | Try |
|---|---|---|
| C and C++ (Clang 22) | `cc`, `c++`, `ar`, `nm`… | `cc /usr/share/ure/examples/paint.c -o paint && ./paint` |
| GNU make | `make` | `make` |
| JavaScript and TypeScript, with a part of Node's API | `js` | `js app.ts` |
| Node.js 26 with npm. Not inside the HTML file: copy `node.urepkg` (10 MB) into the folder and double-click it | `node`, `npm`, `npx` | `npm init -y && npm install express` |
| Python 3.15 with pip | `python3`, `pip` | `python3 -m venv v && . v/bin/activate && pip install pytest` |
| Lua 5.5 | `lua`, `luac` | `echo 'print("Hello from " .. _VERSION)' > a.lua && lua a.lua` |
| Perl 5.44. Not inside the HTML file: copy `perl.urepkg` into the folder and double-click it | `perl`, `prove`, `perldoc`, `cpan` | `perl -E 'say "Hello from $^V"'` |
| Ruby 4.0. Not inside the HTML file: copy `ruby.urepkg` into the folder and double-click it | `ruby`, `irb`, `gem`, `bundle`, `rake` | `ruby -e 'puts "Hello from #{RUBY_VERSION}"'` |
| PHP 8.6 with Composer. Not inside the HTML file: copy `php.urepkg` into the folder and double-click it | `php`, `php -S`, `composer` | `php -r 'echo "Hello from ", PHP_VERSION, "\n";'` |
| Autoconf, Automake, Libtool and m4 (`pkg-config` is built in). Not inside the HTML file: they need `autotools.urepkg` and `perl.urepkg` | `autoreconf`, `automake`, `libtool`, `m4` | `autoreconf -i && ./configure && make` |
| Go 1.27 with modules. Not inside the HTML file: copy `go.urepkg` into the folder and double-click it | `go`, `gofmt` | `go run hello.go` |
| .NET 10 with its SDK: C#, F#, Visual Basic, ASP.NET Core, NuGet. Not inside the HTML file: copy `dotnet.urepkg` into the folder and double-click it | `dotnet` | `dotnet new console && dotnet run` |
| R 4.6, for statistics, with packages from CRAN written in R, C and C++. Not inside the HTML file: copy `r.urepkg` into the folder and double-click it | `R`, `Rscript` | `Rscript -e 'summary(lm(mpg ~ wt, mtcars))'` |
| Kotlin 2.5, for the JVM. Not inside the HTML file: it needs `java.urepkg` and `kotlin.urepkg` | `kotlinc`, `kotlinr` | `kotlinc a.kt -include-runtime -d a.jar && java -jar a.jar` |
| Rust, experimental. Not inside the HTML file: copy `rust.urepkg` (59 MB) into the folder and double-click it. Needs `ure-mt.html` | `rustc` | `rustc -O main.rs && ./main` |
| Git 2.56. Not inside the HTML file: copy `git.urepkg` into the folder and double-click it. Without SSH | `git` | `git clone https://…` |

**Linux programs with windows** can be built from their own source: X11 (`x11.urepkg`), GTK 3 (`gtk.urepkg` as well), SDL 3 and FLTK. For example the editor Geany, with the packages `x11`, `gtk`, `gettext`, `git` and `cmake` installed:

```sh
git clone https://github.com/geany/geany.git && cd geany && pip install meson
meson setup building -Dvte=false -Dc_std=gnu11 -Dcpp_args=-DPTRDIFF_DOESNT_ALIAS_INT
ninja -C building && meson install -C building && geany   # tested with commit 36d963d
```

At the first start in a new folder, URE unpacks the compilers, Python and other programs there (221 MB, in `.ure/programs`). They can be used after a few seconds, while the rest is still being stored.

**Browser**, in the programs menu, opens pages of the web through the same server, with tabs, bookmarks, history and an AI chat in the sidebar (Gemini, ChatGPT, Duck.ai or Claude, on their own sites). It rewrites pages instead of being a whole browser, so some sites do not work. Only that rewriting separates sites from each other and from URE: a hostile page that gets around it could reach your URE folder, so visit sites that you trust, and do not use it for your bank. WebRTC (calls in pages) does not go through the wisp server and shows sites your own address. See [ADR 0048](Docs/architecture/decisions/0048-browser.md).

## Known limits
URE 1.0 is a finished stage, not all of Linux. The most important things that it does not do:

- **It runs source, not binaries.** Programs for Linux have to be compiled for URE, which its own compilers do. ELF, `.exe` and `.deb` files are refused. Java's jars, .NET's assemblies and scripts run as they are.
- **It is slower than the computer.** Compiled C comes closest. Java, Node.js, Python and Ruby are interpreted (Java compiles its busiest methods), so large programs in them start in seconds rather than at once. BlueJ is slow to use.
- **Windows** are for programs with X11, GTK 3, SDL 3, FLTK, Swing and JavaFX. There is no Qt, GTK 4, Wayland, D-Bus or desktop OpenGL (only OpenGL ES 3 through URE's own calls).
- **Git has no SSH**, and there is no `ssh`. Use HTTPS.
- **Rust has no cargo**, and its compiler is old. R draws into files, not into windows.
- **One user, about 55 programs at once,** and files that are being changed are held in memory.
- **The network goes through a wisp server.** Whoever runs it sees where programs connect, but not what they send over TLS.
- **Chrome and Edge** keep files in a folder of yours; Firefox cannot. Only Chrome and Firefox on Linux are tested.
- **Packages are not signed.**

Programs reach the internet through a [wisp server](Docs/architecture/decisions/0033-network.md), `wss://anura.pro/` unless you choose another in Settings or turn the network off. Exact status and limits are in the [compatibility matrix](Docs/compatibility/matrix.md).

## Build and test
Needs Rust (tested with 1.100) with the targets `wasm32-unknown-unknown` and `wasm32-wasip1`, `clang`, LLVM's tools (`llvm-ar`, `llvm-nm`), `gcc`, `make`, `curl` and `patch`. The packages also need `cmake`, `ninja`, `python3`, `unzip` and, for `x11`, `xkbcomp`. Tests, and the packages `java` and `kotlin`, need Node 22.12+ and Chrome.

```sh
cargo xtask build              # dist/ure.html and dist/ure-mt.html, 71 MB each (downloads several hundred MB once, and builds Python from source in five minutes; needs Linux on x86-64)
cargo xtask packages git       # dist/git.urepkg; without a name, it lists what there is
cargo xtask serve              # http://127.0.0.1:8787
cargo test                     # native tests
npm ci
cargo xtask build --testing    # extra build for the WASI conformance suite
npm run test:browser           # Chrome (set CHROME to its path) and Firefox, if installed
```

## Put it on the web
`deploy` is a finished static site: the multithreaded build, and a `vercel.json` with the two headers that shared memory needs (`Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp`). On [Vercel](https://vercel.com), import the repository and choose `deploy` as the Root Directory. Any other server works if it sends the same headers over HTTPS. Every first visit downloads about 70 MB. After a new build, copy it there: `cp dist/ure-mt.html deploy/`.

## Find your way
[Architecture](Docs/architecture/overview.md) · [Decisions](Docs/architecture/decisions/) · [Roadmap](Docs/roadmap.md) · [Third-party software](THIRD_PARTY_NOTICES.md) · [Master guide](Docs/URE_CLAUDE_MASTER_GUIDE.md)

## Licence
URE is open source under either the [MIT licence](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your choice. Contributions are accepted under the same terms. Included third-party software keeps its own licence.
