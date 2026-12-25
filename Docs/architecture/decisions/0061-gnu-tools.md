# ADR 0061: GNU's own tools

Status: accepted, 2026-12-25. Changes ADR 0016 and what followed from it: Toybox and the coreutils in Rust no longer provide these commands.

**Problem.** `grep "a\|b"` found nothing. Toybox takes `\|`, `\+` and `\?` for plain characters, which GNU's grep does not. A script with 250 calls of the kind that build scripts make (`tests/fixtures/tools.sh`) then showed what else differed from Linux: `sed 's/.*/\U&/'`, `xargs -I`, `-L`, `-d` and its quotation marks, `find -newermt` and several letters of `-printf`, `diff` without `-u`, and an `awk` that stopped with an error. Each could be patched, but nobody knows how many more there are: programs on Linux are written for GNU's tools.

**Decision.** GNU coreutils, grep, sed, awk, diffutils, findutils, tar, gzip and patch, with xz and bzip2, are built unchanged for Linux (ADR 0032) and come with URE as the package `gnu`. Toybox keeps the commands that these do not have. The coreutils in Rust stay in `/system/bin`, where they are found until the package is in place, and if it is damaged.

Each command of coreutils is a program of its own, not one program with a hundred names: a small one starts in 5.7 to 6.8 ms, the large one in 7.9 to 9.6.

**Why not later as a package to install.** `configure` and `make` need them from the start, and a different `grep` before and after installing something is worse than either.

**What it costs.** The programs take about 1.9 MB of the HTML file, and their source, which the GPL asks to give along, 4.8 MB. It is one compressed file in `/usr/src/gnu` with the script that builds it, without tests, manuals and translations. URE builds from that same reduced source, so it is known to be complete.

**Measured** in Chrome, multithreaded, beside other work on the computer. Starting takes as long as before (7.5 to 9.5 ms), except for awk (11 ms instead of 8.5).

| with 1.3 MB of text, or all of `/usr` | Toybox | GNU |
|---|---|---|
| `sed s/7/x/` | 9344 ms | 248 ms |
| `sed -n s/7.*9/x/p` | 920 ms | 70 ms |
| `grep -c 77` | 39 ms | 15 ms |
| `grep -c 7.*9` | 88 ms | 18 ms |
| `awk '{s+=$1} END {print s}'` | 484 ms | 216 ms |
| `find /usr` | 3209 ms | 595 ms |

`egrep` and `fgrep` are scripts without the warning that GNU's print since 2022, as in most distributions.

URE's musl has the `BUFSIZ` of glibc since then, 8192 instead of 1024 bytes. Commands that write much text are two to four times as fast with it, and so are other programs for Linux.

In a new folder, these tools arrive during the first seconds (ADR 0062). Until one is there, the one of the same name in `/system/bin` answers instead of letting the user wait. `/bin/sh` does wait, as scripts for Bash need Bash.

They ask more of the system than Toybox did. So since then a link, a named pipe and the place of a socket can be opened as a place only (`O_PATH`), an opened device has the numbers of its path, files take whole blocks of 4 KB, and there is `/proc/self/mountinfo` (`tests/fixtures/linux/places.c`).

**Tested** by `tests/browser/tools.test.mjs`, which compares what `tests/fixtures/tools.sh` prints with GNU's tools on Linux.
