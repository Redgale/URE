# ADR 0039: Programs know what they need not ask

Status: accepted, 2026-12-22; reading on added 2026-12-23.

**Problem.** Every system call is a message to the kernel's worker and one back: 0.1 to 0.2 ms, however little there is to do. `npm ls` made 13,750 calls and waited longer than it computed. Most were the same few steps: open a small file, look at it, read it to the end, close it; and look whether something is there, often the same thing again.

**Decision.** The part of URE inside each process (`crates/runtime/src/ahead.rs`) answers what is certain already.

- **A small file comes with its descriptor.** Opening for reading brings what `fstat` says and up to 128 KB of contents. The calls that follow on that descriptor are answered from it.
- **What need not be answered goes along.** Closing such a file, its position and its close-on-exec mark travel with the next request (`Req::After`), before it.
- **What was seen is remembered.** The kernel counts changes: of names, and of contents. Every answer carries both numbers. What `stat` said is used again as long as they are the same.

**Why this shows nothing old.** Between two answers of the kernel a program cannot know what others have done meanwhile: no order between their acts and its own exists for it. So an answer that was true when the kernel spoke last is as good as a new one. Therefore:

- An opened file's contents are forgotten at any other request or answer, of any thread of the process.
- What was seen is compared with the numbers in the latest answer. While something is being changed, nothing is marked as lasting.
- A program can still compare with a clock. So nothing is used later than 50 ms after the kernel's last answer; and nothing seen is used for longer than 10 seconds, because changes by other computers on a network drive are never reported.
- Where that reasoning fails, nothing is brought along: in programs whose threads run in several workers and share memory, and from the moment a program locks files. In browsers that do not report changes made by others (all but Chrome), nothing seen is remembered.
- Paths through links, and `/dev` and `/proc`, are always asked for.

**Reading on.** A program that reads a large file in pieces of up to 64 KB asks for each piece. From the second one in a row on, the request is `Req::ReadOn`, and about 256 KB more come along; the pieces that follow are taken from there. The kernel counts only what the program asked for as read. If the program does anything else, it first hears how far the program really came, and the rest is forgotten, by the same rules as above. Of a pipe, a terminal or a connection nothing more than asked for is ever taken, because others could read it too.

**Gathering.** Clang writes its plan (`-###`) byte by byte, which cost `cc` 1,450 messages on each side. With `URE_GATHER=2` in its environment, small writes of a program to descriptor 2 go together with its next request. `cc` sets this for that one step.

**Signals held back (2026-12-25).** Bash holds SIGCHLD back twice in every turn of a loop, once it has run a program, and each time asked the kernel. A signal that has a handler, or is ignored, waits in the kernel until the program's next request anyway. So holding such signals back is now noted in the program and travels with that request, or not at all if it is over by then. The kernel hears at once of any other signal, and of one that was already held back, as it may be due. After 256 such changes in a row the kernel is asked, so that a waiting signal is handled. A turn of an empty loop: 95 → 11 µs.

**Also found.** Closing a file looked at every file that URE knew. Now that happens only when the kept contents exceed their limit.

**Measured** (Chrome, the third run of each, in ms, before and after):

| | `ure.html` | `ure-mt.html` |
|---|---|---|
| `npm ls` | 2,620 → 1,456 | 2,482 → 1,666 |
| Python with four large imports | 419 → 382 | 393 → 348 |
| `cc hello.c -o h && ./h` | 424 → 315 | 336 → 283 |
| `ls` ten times, from Bash | 307 → 216 | 185 → 184 |
| `java Hello.java` | 1,892 → 1,908 | 1,945 → 1,863 |

Java computes most of that time.

Reading on, together with larger pieces in `cp` (1 MB instead of 8 KB), `ure.html`, one run each: `cp` of 76 MB 4.9 → 1.0 s, `cat` of it 2.7 → 0.6 s, `dd bs=4k` of 64 MB to `/dev/null` 7.9 → 4.3 s. `pkg` also unpacks each file once instead of twice, and its unpacking and hashing are compiled for speed: installing Java again took 4.7 s and takes 3.4 s. A first installation takes 6.5 s, or about 20 s while URE still sets itself up in a new folder.

**Tested.** `crates/runtime/src/ahead.rs` (what may be answered, and when not), `crates/kernel/tests/kernel.rs` (what the kernel promises), and every browser test, since all programs go this way.

**Alternatives.** Shared memory with the kernel's tables needs a page that is isolated, which `ure.html` is not. A cache with a time limit alone would be simpler, and wrong whenever two programs work together on files.
