# ADR 0002: Write-back VFS over the selected folder, with a crash journal

Status: accepted, 2026-12-15; the journal moved from OPFS to IndexedDB (ADR 0005), because OPFS does not exist on `file://`. Evidence: `prototypes/p1-host-risks/results-chrome158.json`.

## Measurements (Chrome 158, Linux, SSD)
| Operation | User's folder | OPFS |
|---|---|---|
| Replace a 4 KB file (`createWritable`...`close`) | **62 ms** | 2.9 ms |
| Create an empty file | 0.4 ms | 0.6 ms |
| Read a 4 KB file | 0.9 ms | 1.1 ms |
| Append 4 KB and flush (sync access handle) | not available | 1.3 ms |
| Directory `move()` | absent | absent |

## Decision
- The **selected folder is the durable home**. `createWritable()` already replaces a file atomically, so a committed file is never half-written.
- The kernel keeps open file contents in a memory working set. Namespace changes (create, mkdir, unlink, rename) go through immediately; **contents are written back** on close or after a short delay, several files at once.
- Every content change is also appended to a **journal in IndexedDB**, with a checksum per record. Opening a root replays it. The journal belongs to the browser profile *and* the page address.
- `fsync` waits for the commit to the user's folder.
- A blocked process waits in its own worker, so neither the UI nor the kernel freezes, and nothing needs preloading.
- If a file changed outside URE while URE had unsaved changes, both versions are kept: one goes to `/.ure/recovered/`.

## Durability window
| Event | Result |
|---|---|
| Tab or browser crash | Writes survive in the journal, except possibly the last few milliseconds, and are replayed at next open **in the same browser profile, from the same address** |
| Power loss | Recent journal writes can be lost; browsers do not flush IndexedDB to disk on every commit |
| Folder copied to another machine before flush | Only committed files travel. The taskbar shows unsaved work |
| Permission revoked | Changes stay in memory and journal. The user is asked to reconnect |

## What URE remembers of the folder (2026-12-22)
Chrome tells through `FileSystemObserver` what others change in the folder, within about 5 ms (measured on Linux, also for 20,000 files at once). While it does, URE believes what it knows of files, missing files and listings for 30 seconds, or until it hears of a change; without it, for one second. Opening a file to read it again then needs no question to the browser. What replaces or removes something always asks. The limit of 30 seconds is for folders on a network drive, where the browser hears nothing of what other computers do.

A file of up to 1 MB that a program has just written and now renames (as installers and editors do) is not moved by the browser, which takes 55 ms, but written again in the background under its new name; the journal holds it meanwhile.

## Cannot do
Symlinks, hard links, POSIX modes and owners (the browser API has none). Modification times set by programs last only for the session. Directory rename moves file by file: after an interruption each file is in the old or the new place, never lost. A file being modified is held in memory.

## Evolution
Backends implement one small interface (memory, directory handle). OPFS uses the same directory-handle backend and serves browsers without `showDirectoryPicker`, with zip import/export.
