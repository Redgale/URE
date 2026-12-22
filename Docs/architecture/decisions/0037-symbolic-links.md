# ADR 0037: URE keeps symbolic links itself

Status: accepted, 2026-12-22.

**Problem.** Browsers can neither create nor show symbolic links in a folder. npm links the commands of every package into `node_modules/.bin`, so `npx` failed; `ln -s`, archives with links and many build scripts failed as well.

**Decision.** URE keeps links in one file of the user's folder, `/.ure/links`, and its file system follows them.

- **The file** has a line for each change: path, target and time, with tabs. A path alone means that the link has gone. It is written like any other file, so the journal protects it, and it is written anew when most of it is out of date. In memory the whole list is an index (`crates/vfs/src/links.rs`).
- **Following** happens in one place, `Vfs::follow`, step by step as on Linux: `..` after a link leads to the parent of what the link leads to, and after 40 links the answer is `ELOOP`. `open`, `stat` and the others below it never see a link in the middle of a path.
- **Permissions** are checked on the path that a link leads to. A link can lead out of a directory that a program opened, as on Linux, but never to files that the program may not use.
- **What is really there wins.** If other software makes a file where a link was, the file is what programs see, and the link is dropped.
- **Both C libraries and the desktop know links**: `symlink`, `readlink`, `lstat`, `O_NOFOLLOW` for programs for WASI and for Linux; Files marks links, shows in Properties where they lead, and deletes, moves and copies the link itself; ZIP files keep them in both directions.

**coreutils.** On WASI, uutils' coreutils 0.9.0 does without what most WASI systems lack: `cp` refuses links, two files of the same size and kind count as the same file (so `cp a b` could refuse, and `cp -r` left files out), and every file counts as one that may not be written (so `mv` asked before it replaced something). URE answers all of this, so `tools/coreutils.patch` and `tools/no-modes.c` make coreutils ask.

**Tested.** `tests/fixtures/linux/links.c` (C) and `tests/fixtures/links.sh` (`ln`, `cp`, `mv`, `rm`, `find`, `tar`, `readlink`, `realpath`, Bash's `cd` and tests) print the same as on Linux, in both builds.

**Limits.**

- Other software does not see URE's links, and URE does not see links that other software made: Chrome leaves them out.
- No hard links: `link` fails with `EPERM`, as on a FAT disk. Two names for one file could not be kept true when other software replaces one of them.

**Alternatives.** A small file in the place of each link, as Cygwin does, would show in other software and look like a file to it, and every opening of a file would have to ask whether it is one. Copies instead of links become different files at the first change.
