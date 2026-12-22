# URE architecture overview

```text
 Page                                Kernel worker                       Process workers
┌──────────────────────────┐        ┌──────────────────────────────┐    ┌──────────────────────┐
│ Desktop, window manager  │  USI   │ System calls + grant checks  │USI │ WASM program         │
│ Terminal, Files, Editor, │◄──────►│ Process table, pipes, ttys   │◄──►│  └ WASI P1 adapter   │
│ System Monitor, Settings │        │ VFS working set, journal     │    │ (the shell is one)   │
└──────────────────────────┘        └──────────────┬───────────────┘    └──────────────────────┘
                                                   │
                        Selected folder (durable) + IndexedDB (crash journal)
```

Everything is Rust compiled to WASM, packed into one HTML file. A content security policy in the file forbids all network access except WebSockets, through which programs reach the outside by way of a [wisp server](decisions/0033-network.md).

| Crate | Responsibility |
|---|---|
| `usi` | The contract: system calls, replies, error codes, shared-memory layout |
| `vfs` | Paths, storage interface, write-back working set, journal and recovery |
| `kernel` | System calls, processes, pipes, terminals, permissions, folder setup and upgrade |
| `runtime` | What runs inside each process worker: both transports and the WASI adapter |
| `web` | Browser side: `host`, `storage`, `idb` in the kernel worker; `desktop` in the page |
| `pkg` | Package format, installing, checking and removing |
| `ure-sys`, `sh` | SDK for programs that use USI directly, and the shell built on it |
| `cc`, `rust`, `js` | Commands in the optional packages: drivers for Clang and rustc, and the JavaScript runtime |
| `xtask` | Builds the system image, the two HTML files and the packages; development server |

`usi`, `vfs`, `kernel` and `sh` contain no browser code and are tested natively. JavaScript is limited to `crates/web/assets/loader.js`, `crates/runtime/src/prelude.js`, and Node's API inside `js` (`crates/js/src/node`). `sdk/` has the C header, the additions to the C library, and make's configuration.

Decisions and their evidence are in [decisions/](decisions/). What works, and how well, is in the [compatibility matrix](../compatibility/matrix.md).

## The folder
`/.ure` metadata and recovered files (programs can never write here) · `/system` programs shipped with URE, replaced on upgrade · `/usr` `/opt` `/apps` installed software · `/home/user` · `/tmp` `/var`

## Main constraints
- Choosing a folder works only in Chromium browsers. Elsewhere URE uses the browser's own storage, or memory, with ZIP import and export.
- Shared memory needs COOP/COEP response headers, so the multithreaded file needs a server. Without them it falls back to JSPI.
- Many package registries and servers will be limited by CORS. No proxy is used, and none will be added silently.
- Background tabs can be suspended. URE is not a daemon host.
