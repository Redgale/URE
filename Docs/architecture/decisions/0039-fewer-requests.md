# ADR 0039: Programs know what they need not ask

Status: accepted, 2026-12-22.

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

**Gathering.** Clang writes its plan (`-###`) byte by byte, which cost `cc` 1,450 messages on each side. With `URE_GATHER=2` in its environment, small writes of a program to descriptor 2 go together with its next request. `cc` sets this for that one step.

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

**Tested.** `crates/runtime/src/ahead.rs` (what may be answered, and when not), `crates/kernel/tests/kernel.rs` (what the kernel promises), and every browser test, since all programs go this way.

**Alternatives.** Shared memory with the kernel's tables needs a page that is isolated, which `ure.html` is not. A cache with a time limit alone would be simpler, and wrong whenever two programs work together on files.
