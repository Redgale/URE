# ADR 0062: The built-in programs lie in a few files

Status: accepted, 2026-12-25. Changes how the packages inside the HTML file get into a folder (ADR 0016) and what a new folder contains.

**Problem.** Bash, the compilers, Python and the rest are about 5,000 files, 221 MB. Each was written into the user's folder. The browser takes several steps for every file, checks it when it is closed, and one worker unpacked them all in order. A new folder had its programs after 20 to 45 seconds, and in Firefox after more than a minute. Whoever wanted one of the last ones waited.

**Decision.** The contents stay together. The folder gets them in pieces of 8 MB (`.ure/programs/<id>/0`, `1`, …) next to an index that says which file begins where. `kernel::packed` is a storage backend between the kernel's file system and the folder, and shows both as one tree:

- A file of the folder covers the program's file of the same name. Writing always goes into the folder, so a changed file is an ordinary one that every other program of the computer can open.
- Removing a program's file adds its name to a list (`.ure/programs/<id>.removed`, or `early` while the programs are still being stored). The list is saved a quarter of a second after the first removal, as `pkg remove` removes thousands.
- Moving copies, and then removes.
- Each package still has a record in `/var/packages`, made from the index. `pkg list`, `check`, `remove` and `upgrade` know no difference.

**The setup.** The HTML file has the contents as pieces of 32 MB, each compressed on its own, and as many workers as there are processors unpack them side by side. The kernel knows the index first and shows all files at once. Opening one waits until its piece is unpacked, not until it is stored. Meanwhile another worker makes room in the folder and stores the pieces. `/var/state/builtin.json` is written last and says that the folder is complete; until then every start continues with the pieces that are missing.

**URE's own system files** (`/system`, and what it brings for `/etc`) are not written at all. The page has them in memory at every start, so the same layer shows them from there. An upgrade needs no writing either, and a folder always has the system files of the page that opened it. Before, only another version number replaced them. The version is 0.3.0 since then, so that an older page that opens such a folder writes its files again.

**What gives way.** As before: a file that the user had there, or changed, is kept as `<name>.yours`. In folders from before, where each program is a file, those that are unchanged are removed, and the rest are kept that way. Packages that the user removed stay removed, until Settings puts them back.

**Why pieces of 8 MB.** While Chrome checks a file that has been written, everybody else who wants something from the folder waits. After one file of 221 MB that took 10 to 15 seconds. With pieces written one after the other, the longest wait in a test was below one second.

**Measured** in a new folder, on a quiet computer, from the choice of the folder: in Chrome the desktop is there after 0.3 s, a C program has been compiled and run after 2.0 s (`ure.html`) and 2.7 s (`ure-mt.html`), and everything is stored after 6 to 11 s. In Firefox the desktop is there after about 2 s.

**What it costs.**
- The programs cannot be opened with other programs of the computer, as they are no files there. Copying one inside URE makes it one.
- The HTML file grows from 69.6 to 71.3 MB, because the compression starts anew in each piece.
- Until everything is stored, the browser keeps up to 221 MB for the page, in memory or in its own temporary files.

**Other ways.** Unpacking to the browser's private storage would be as fast, but then the folder would not be complete, and could not be taken to another computer. Reading straight from the compressed data at every start would need no storage, but takes seconds each time.

Packages that are installed later are still files of their own.
