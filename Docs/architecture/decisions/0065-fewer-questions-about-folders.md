# ADR 0065: Fewer questions about folders

Status: accepted, 2026-12-25. The last round of tuning before 1.0.

**Problem.** `git add` of many files took 7.5 ms for each. The browser was asked 22 times per file, of which 10 questions were about folders. The questions were counted, as times depend on what else the computer does.

**Causes.**

- Git first tries to make an object in a folder that is not there yet. URE took that for a sign that its handles were out of date, forgot them all, and walked down the whole path again.
- For each file inside `.git`, the browser was asked whether that is URE's own repository or one from outside ([ADR 0002](0002-vfs-and-persistence.md) and `vfs::names::otherwise`), which Chrome protects.

**Decision.** While the browser reports changes, and has just proved that it does so in time (`HandleBackend::told`), URE relies on that:

- A handle whose folder is gone has been thrown away already, so a miss is a miss.
- A folder that the listing does not have is not asked for, and a new folder's handle is kept.
- A repository whose handle has URE's second form is URE's own. If somebody puts another beside it, the browser reports that and the handle goes.

Where the browser does not report changes, everything is asked as before.

**Also corrected.** Programs believe what they saw while the count of changes stays the same ([ADR 0039](0039-fewer-requests.md)). When the browser was late, its share was left out of the sum, so the sum could go back and in rare cases meet an old value. Now its last known share stays in.

**Measured** in `ure.html` on a quiet computer, 1,000 small files, the middle of several runs:

| | before | after |
|---|---|---|
| questions to the browser for each file, `git add` | 21.8 | 10.7 |
| `git add` | 7.5 s | 5.9 s |
| `git clone` of a folder beside it | 6.1 s | 5.3 s |
| `cp -r`, with the repository | 7.4 s | 6.5 s |
| `rm -rf`, with the repository | 3.2 s | 3.2 s |
| `npm install express` | 5.0 s | 4.8 s |
| `java Hello` / a Swing window | 0.35 s / 0.97 s | 0.36 s / 0.96 s |

`git.test.mjs` counts the questions. `crates/vfs/tests/orders.rs` stores and replaces files while the storage answers in random order, and checks that only writing changes a file's time.

**What stays slow.** Each object is a file of its own, which the browser creates, writes, checks and puts in place. Cloning the whole history of a large project takes minutes (Geany's: 344 s), most of it Git's own work on 56,650 differences. `git clone --depth 1` takes 15 s.
