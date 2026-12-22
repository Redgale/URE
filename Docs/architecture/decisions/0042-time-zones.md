# ADR 0042: Programs learn the time zone from /etc/localtime

Status: accepted, 2026-12-22.

**Problem.** Programs asked for the time in different ways and got different answers. Bash, Python and C programs knew only UTC, coreutils used today's offset for every date, and Node had an offset without a name. A browser tells the name of the user's zone, but gives programs no database.

**Decision.**

- **The database is a package** in the page, `tzdata`: the IANA files in `/usr/share/zoneinfo`, from the crate `jiff-tzdb` at a pinned version. It adds 87 KB to the page.
- **`/etc/localtime` is a link** to the zone that the browser reports. URE writes it when that zone changes, not at every start, so a zone that the user set by hand stays. `/var/state/timezone` has the last one.
- **`TZ` is no longer set** by the terminal. As on Linux, it is for whoever wants another zone.
- **C programs** read the files as musl does. wasi-libc has only stubs for this, which `sdk/libc/tz.c` replaces for programs that URE builds.
- **musl's rules are corrected** in three places, in `sdk/musl/src/time/__tz.c` too: `TZ=EST5EDT` without rules uses the file of that name or the rules of the United States, a zone without summer time has its one name twice, and rules before 1970 find the right weekday.
- **coreutils** asks for `TZ` only. `tools/modes.c` answers with the zone to which `/etc/localtime` leads. `touch -d` took local times for UTC, which `tools/coreutils.patch` changes.
- **The user's own zone is written first**, all others after every other program in the page. 598 small files would otherwise delay the C compiler in a new folder by one to four seconds.

**Tested.** `tests/fixtures/zones.sh` and `zones.c` print the same as on Linux, in both builds: Bash, `date`, `ls`, `stat`, `touch` and C programs with both C libraries, in six zones, from 1970 to 2100.

**Limits.** With rules in `TZ` instead of a name, glibc has no summer time before 1970; URE has. A change of the computer's zone is seen at URE's next start.

**Alternatives.** The browser can compute any offset itself (`Intl`), but each program would then need a call of its own to ask, and programs that read the files would still find none.
