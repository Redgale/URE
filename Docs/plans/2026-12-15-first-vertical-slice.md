# First vertical slice: plan and outcome

**Goal:** Open URE in a browser, pick a folder, and run real WASM programs from a terminal on a managed desktop, with changes saved to that folder.

**Spec:** `Docs/URE_CLAUDE_MASTER_GUIDE.md` (Phases 1-4, Part XX). **Decisions:** ADRs 0001-0005.

The plan began in TypeScript and was redone in Rust when the single-file and Rust requirements arrived (ADR 0005).

| Task | Outcome | Evidence |
|---|---|---|
| 1. USI | Done | `crates/usi` |
| 2. VFS, write-back, journal, recovery | Done | `crates/vfs/tests` (21) |
| 3. Kernel | Done | `crates/kernel/tests` (27) |
| 4. Runtime, both transports, WASI P1 | Done; 62 of 72 conformance tests pass, the rest are explained | `tests/browser/conformance.test.mjs` |
| 5. Shell | Done without control flow, subshells and `$(...)` | `crates/sh/tests` (7) |
| 6. System image, setup, upgrade | Done | `crates/kernel/tests/root.rs` |
| 7. Desktop | Done | `tests/browser/desktop.test.mjs` |
| 8. Browser tests | Done, both builds | `tests/browser` |

## Failure modes and the tests that cover them
| Failure | Test |
|---|---|
| Browser dies with unsaved changes | `desktop.test.mjs`, "a browser that dies" (kills the Chrome process) |
| The folder refuses writes, then recovers | `desktop.test.mjs`, "a write-protected folder" (uses file modes; losing the browser's *permission* is not automated) |
| A file changes outside URE while unsaved inside | `crates/vfs/tests` for the VFS, `desktop.test.mjs` for the editor |
| Endless loop, endless output, process flood | `desktop.test.mjs` "Ctrl-C", `modes.test.mjs` "never stops computing" and "dozens at once" |
| Access outside grants, also through `..` | `crates/kernel/tests`, `desktop.test.mjs` "cannot change the system" |
