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
- The kernel keeps open file contents in a memory working set. Namespace changes (create, mkdir, unlink, rename) go through immediately; **contents are written back** after a short delay, several files at once (see below).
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
Chrome tells through `FileSystemObserver` what others change in the folder, within about 5 ms (measured on Linux, also for 20,000 files at once). While it does, URE believes what it knows of files, missing files and listings for 30 seconds, or until it hears of a change; without it, for one second. Opening a file to read it again then needs no question to the browser. What replaces or removes something always asks. The limit of 30 seconds is for folders on a network drive, where the browser hears nothing of what other computers do. Chrome begins once URE has been quiet for about 1.8 seconds after it starts (measured: 1.7 to 4.4 seconds when nobody types, and 1.8 seconds after the first pause when someone does), so the first moments go without it.

A file of up to 1 MB that a program has just written and now renames (as installers and editors do) is not moved by the browser, which takes 55 ms, but written again in the background under its new name; the journal holds it meanwhile.

## Many small files (2026-12-22)
Package managers write thousands. Measured in Chrome 158, with files of 600 bytes:

| | per file |
|---|---|
| Creating an empty file and asking for its state | 0.7 ms |
| Writing `.txt`, `.json` or `.md`, 8 or 32 at once | 0.8 ms |
| Writing `.js` or a file without an ending, one at a time | 91 ms, of which Chrome waits 52 ms in `close()` |
| the same, 8 at once | 8.5 ms |
| the same, 64 at once | 1.8 ms |

Chrome checks files that could be programs, like downloads, and waits meanwhile. So:

- Files up to 256 KB are saved 64 at once, larger ones 8 at once, as each needs its size in memory.
- While programs go on changing files, saving waits for a pause of a quarter of a second, but not longer than 5 seconds nor for more than 64 MB. If it has to begin while they work, it saves 12 at once, because their own questions queue behind these. The journal has everything meanwhile.
- The browser's handles for files are kept, so that saving a file does not look it up again.
- Chrome often reports a change before it answers the call that made it. URE notes what it is about to make or remove, and so does not take it for the work of others, which would cost it what it knows of the folder.
- Chrome's reports can also be very late: for every folder that appears it [looks through everything around it again](https://github.com/chromium/chromium/blob/main/content/browser/file_system_access/file_path_watcher/file_path_watcher_inotify.cc). With 500 new folders beside 4,000 others a file from outside was seen after 30 s. So while programs ask about files, URE makes and removes a small file (`/.ure/heard-…`) at most every 0.7 s. What it knows of the folder is believed for long only if one of these was reported in the last 2.5 s, and for one second otherwise. The same file is now seen after about 2 s, and programs are as fast as before.
- A file is saved once the browser has replaced it. That another program removes it in the same moment is not a failure to save it. Until 2026-12-24 URE took it for one, and wrote the removed file again.

Creating 700 files went from 4.5 s to 1.1 s, unpacking 1,600 from a tar file from about 14 s to 9 s in `ure.html` and 6.5 s in `ure-mt.html`. In a new folder all of this is slower until URE's own files are written.

## Going through many files (2026-12-25)
`find`, `ls -l`, `grep -r` and package managers list a folder and then ask about each file in it. Each such question took two trips to the browser, one after the other: one for the handle, one for the state.

- A listing brings a handle for everything in it, and URE keeps those. It also says what is a folder, so that is not asked again.
- From the third file in a row of one folder on, the next ones by name are asked about together: 4, then 8, 16 and 32. Most programs look at only one or two files of a folder, and for those nothing changes.

The first `find` through `/usr` (4,417 files) went from 13.6 to 4.4 s in `ure-mt.html` and from 14.2 to 5.0 s in `ure.html`, both beside a running test suite. On a quiet computer it now takes 3.1 and 3.6 s.

## Cannot do
Owners (the browser API has none). Links, modes and set times are kept by URE itself ([ADR 0037](0037-symbolic-links.md), [ADR 0041](0041-what-the-browser-does-not-store.md)). Directory rename moves file by file: after an interruption each file is in the old or the new place, never lost. A file being modified is held in memory.

**Repositories.** Chrome keeps pages from making a `.git`, and from writing the parts of one that name programs to start. URE respects that. What URE makes under this name is stored as `.gi` and U+F074, which no program outside takes for a repository; a `.git` from outside comes first and stays protected.

**When it saves.** Changed files are saved shortly after the last write. That waits while programs write, remove or move files, at most until the usual limit, because many small saves in between slow both down.

## Evolution
Backends implement one small interface (memory, directory handle). OPFS uses the same directory-handle backend and serves browsers without `showDirectoryPicker`, with zip import/export.
