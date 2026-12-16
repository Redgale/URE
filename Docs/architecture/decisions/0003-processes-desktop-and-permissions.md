# ADR 0003: Kernel worker, one worker per process, desktop as a client

Status: accepted, 2026-12-15; UI technology replaced by ADR 0005.

## Decision
- **The kernel is a dedicated worker.** It owns the VFS, process table, open files, pipes, terminals and permission checks. On the main thread, UI work would stall every system call and a busy program would stall the UI.
- **Each process is its own worker**, created and terminated by the kernel. An infinite loop can always be stopped.
- **Spawn, not fork.** A child gets explicit argv, env, cwd, three streams and grants no wider than its parent's.
- **Permissions are path grants** (`ro`/`rw`) checked in the kernel on every path call, never in the process worker. `/.ure` is never writable by programs.
- **The desktop is a USI client** over the same calls. First-party apps (Terminal, Files, System Monitor, Settings) are trusted UI code on the main thread; they are not sandboxed, and third-party apps will not be loaded that way.
- **The desktop UI is Rust driving plain DOM** (ADR 0005). The window manager is small, and a framework would become a de facto app ABI.
- **Terminal line discipline, Ctrl-C and foreground jobs live in the kernel**; the desktop only draws.
- **The desktop's own access** is everything except `/.ure`. Programs started from it get `/` read-only and `/home /tmp /usr /opt /apps /var` writable, so no program can change `/system`.

## Cannot do
Catchable signals, exact CPU accounting (browsers expose none per worker), and protection from a browser that suspends background tabs.

## Open
Network model, GUI surfaces for WASM programs, third-party and app isolation (likely sandboxed iframes) each need their own ADR.
