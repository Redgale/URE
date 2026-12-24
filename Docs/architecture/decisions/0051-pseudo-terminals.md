# ADR 0051: Pseudo-terminals, and what a program computes when it has threads

Status: accepted, 2026-12-23. Extends ADR 0032 (Linux programs) and 0047 (a true `fork`).

**Problem.** `script`, `expect`, test suites, editors with a terminal inside and the languages' own libraries (`pty` in Ruby, `proc_open` with `pty` in PHP) give another program a terminal of their own making. URE had terminals only for its windows, and one name for all of them, `/dev/tty`.

**Decision**
- A pseudo-terminal is the same `Tty` as a window's, with the same keys, lines, echo and signals. What it prints is kept for the program that has the other end, instead of going to a screen. `/dev/ptmx` makes one, `unlockpt` lets others open it as `/dev/pts/N`.
- The windows' terminals are numbered in the same row, so `tty` and `ps` name them as on Linux.
- A session gets its terminal as on Linux: its leader opens one that belongs to nobody (without `O_NOCTTY`), or asks for it (`TIOCSCTTY`). When the leader ends, or the other end closes, those in front get `SIGHUP`.
- What `tcsetattr` sets is kept whole, so `tcgetattr` gives it back. The keys for erasing, ending and interrupting are those that were set.
- A terminal can be opened by its number only from the same launch: what the user started from one window cannot type into another's (guide 3.8).

**What is not there:** `^S` and `^Q` (`IXON` is off), packet mode, `TIOCSTI`, and flags beyond echo, lines, signals and line ends, which are kept but do nothing.

## Computing time

`times`, `top`, load averages and now `ITIMER_PROF`, `ITIMER_VIRTUAL` need to know when a program computes. For the kernel that is while no call of it waits. A program with threads always has one call open, that for signals, so it seemed idle. That call is now one of its own (`Req::AwaitSignal`) and does not count, and the program says when all its threads wait for each other or for time (`Req::Idle`).

It still counts as waiting while one of its threads waits in a call to the system (`read`, `sleep`) and another computes: the kernel cannot see the second.

**Clocks of threads** (2026-12-24). Only one thread of a program runs at a time, and `threads.js` hands over the turn, so it can add up each one's turns without its waits. `ure_v0.thread_ms` gives that time, and musl's side of the system calls uses it for `CLOCK_THREAD_CPUTIME_ID`, `CLOCK_PROCESS_CPUTIME_ID` and `pthread_getcpuclockid`; Java uses it for `ThreadMXBean`. For the process's clock it is the sum, so that clock also counts a thread that computes while another reads. `times`, `getrusage` and `top` still ask the kernel and are told too little then. The time is what passed, so a busy computer makes it longer than Linux would say.

**Tested.** `tests/fixtures/linux/pty.c`, `events.c`, `threads.c` print the same on Linux and in URE, in both builds.
