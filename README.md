# URE — Universal Runtime Environment

A desktop environment in one HTML file. It runs WebAssembly programs as real processes, with a shell, a window manager and a file system, and keeps everything in a folder you choose. Nothing is sent to a server.

## Use it
Open **`dist/ure.html`** in Chrome or Edge (double-click works) and choose an empty folder. URE installs itself there, and opening the file again continues where you were.

| | `ure.html` | `ure-mt.html` |
|---|---|---|
| Build | Single-threaded | Multithreaded: shared memory and WASI threads |
| Open from | Disk, or any server | A server with isolation headers: `cargo xtask serve` |

In Firefox, which cannot open folders, URE keeps files in the browser's storage (from a server) or in memory (from disk). Settings has ZIP export and import.

The button next to **URE** on the taskbar turns on full screen. In Chrome and Edge it also locks the keyboard, so keys such as Ctrl+W, Ctrl+T and Alt+Tab go to URE; hold Esc to leave.

Try in the terminal: `help`, `ls /system/bin`, `seq 1 1000 | sort -rn | head`, or copy a `wasm32-wasip1` program into the folder and run it.

## What to expect
URE has a terminal with a POSIX-style shell, 74 standard commands (uutils coreutils), Files, a text editor, a System Monitor and Settings. Languages come as packages. Copy a package into the folder and double-click it in Files, or run `pkg install FILE`:

| Package | Gives you | Try |
|---|---|---|
| `clang.urepkg` (29 MB) | C and C++: `cc`, `c++`, `ar`, `nm`… | `cc /usr/share/ure/examples/paint.c -o paint && ./paint` |
| `make.urepkg` (2.5 MB) | GNU make | `make` |
| `js.urepkg` (1.6 MB) | JavaScript and TypeScript, with a part of Node's API | `js`, `js app.ts` |
| `rust.urepkg` (59 MB), experimental | `rustc`. Needs `ure-mt.html` and the package `clang` | `rustc -O main.rs && ./main` |

There is **no network, Python, Java, npm, pip or cargo yet**; see the [roadmap](Docs/roadmap.md). Exact status and limits are in the [compatibility matrix](Docs/compatibility/matrix.md).

## Build and test
Needs Rust (tested with 1.100) with the targets `wasm32-unknown-unknown` and `wasm32-wasip1`, and `clang`. Packages also need `llvm-ar`, `curl` and `patch`. Tests also need Node 22.12+ and Chrome.

```sh
cargo xtask build              # dist/ure.html and dist/ure-mt.html
cargo xtask packages           # dist/clang.urepkg, make.urepkg, js.urepkg (downloads about 155 MB once)
cargo xtask packages rust      # dist/rust.urepkg, see ADR 0012
cargo xtask serve              # http://127.0.0.1:8787
cargo test                     # native tests
npm ci
cargo xtask build --testing    # extra build for the WASI conformance suite
npm run test:browser           # Chrome (set CHROME to its path) and Firefox, if installed
```

## Find your way
[Architecture](Docs/architecture/overview.md) · [Decisions](Docs/architecture/decisions/) · [Roadmap](Docs/roadmap.md) · [Third-party software](THIRD_PARTY_NOTICES.md) · [Master guide](Docs/URE_CLAUDE_MASTER_GUIDE.md)

## Licence
URE is open source under either the [MIT licence](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your choice. Contributions are accepted under the same terms. Included third-party software keeps its own licence.
