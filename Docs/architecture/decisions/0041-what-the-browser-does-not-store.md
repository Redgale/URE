# ADR 0041: URE keeps modes, named pipes, hard links and times itself

Status: accepted, 2026-12-22.

**Problem.** A folder that a browser opens has no modes. `chmod` did nothing and everything was 644 or 755, so programs that protect a file (`ssh`, `git`, installers) or rely on being refused behaved wrongly. `mkfifo` and `link` failed, a socket's name was an ordinary file, and the times that a program set were forgotten when URE closed.

**Decision.**

- **Modes** are kept as links are ([ADR 0037](0037-symbolic-links.md)): in memory, and in `/.ure/modes`, to which each change adds a line. Only what differs from the usual is kept: 644 for a file, 755 for a folder. Ordinary files cost nothing.
- **They are obeyed.** URE's user owns everything, so the owner's three bits decide: reading, writing, starting a program, entering a folder, and making or removing names in it. A refusal is `EACCES`. The desktop itself is not bound by them, so that nobody locks themselves out of their files.
- **A file without a mode** shows as 755 when it is in a folder of programs (`bin`, `sbin`, `libexec`), or when it begins like a program (`\0asm`) or a script (`#!`). Files that come from outside URE have no mode, and should start. To read the first bytes of every file that `ls` shows would be slow, so only names without an ending or with `.sh`, `.out` or `.wasm` are looked into; others with such a beginning can be started, but show as 644.
- **A script that a program writes** gets the mode 644 when it is closed, so that it starts only after `chmod +x`, as on Linux. What a compiler writes may be started at once.
- **`umask`** belongs to the process in the kernel and is passed on to its children.
- **Programs for WASI** get a mode in the upper bits of the device number, which URE's C library takes out again, since WASI's `stat` has no place for it. Programs built with an older library see an unusual device number for such files, and nothing else.
- **A named pipe** is an entry in the list of links with a mode in place of a target. Its data is in the kernel only while somebody has it open. Opening waits for the other side, as on Linux. The name of a socket is kept in the same way.
- **Hard links** are entries in the same list. One name has the file in the folder; the others point to it, and every operation on them reaches that file. Programs see one inode number and a count of names. When the name that has the file is removed, the file moves to the next name.
- **Times that a program sets** are in `/.ure/times`, with the time that the browser gave the file. If that differs later, somebody has changed the file, and the kept time no longer counts.
- **When a file was written** is kept there as well (since 2026-12-25). The browser dates a file by when it stored it, up to seconds after a program wrote it. Until then the right time was known only until URE closed, and in the next session Ninja built everything again. This makes a line of about 80 bytes for each file that programs write, except in `/.ure`.
- **Reading does not change the access time**, as on a Linux file system mounted with `noatime`, which `/proc/mounts` says. A program can set it.

**Tested.** `tests/fixtures/linux/modes.c`, `tests/fixtures/linux/fifo.c`, `tests/fixtures/linux/hardlinks.c`, `tests/fixtures/modes.sh` and `tests/fixtures/hardlinks.sh` print the same as on Linux, in both builds.

**Limits.** There is one user, so the bits for group and others are only kept. Set-user-ID has no effect. Other software sees neither modes nor pipes, and of a file with several names only the one that has the data. If it replaces that file, all names show the new one.

**Alternatives.** Keeping the mode of every file would make a line for each file that `npm install` or `tar` writes. To show everything as 777, as some systems do for foreign disks, breaks programs that check that a file is private.
