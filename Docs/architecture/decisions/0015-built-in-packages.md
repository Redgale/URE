# ADR 0015: C, C++, make and JavaScript are inside the HTML file

Status: accepted, 2026-12-16. Changes ADR 0006 for these three.

**Problem.** A system without a compiler and make does not feel like one. As separate files they had to be found, copied and installed first.

**Decision.**
- The HTML file carries them in one xz stream (107 MB become 21 MB, or 28 MB as text). gzip would need 32 MB. The decoder is `lzma-rust2`, in Rust, and takes 1.3 seconds.
- They stay ordinary packages: same files, same records in `/var/packages`, and `pkg list`, `check` and `remove` work on them. Only putting them in place is new (`crates/kernel/src/builtin.rs`).
- A folder gets them at its first start, and again when a new URE file brings other versions. The note `/var/state/builtin.json` says what was put in place. What the user removed therefore stays away, until Settings → Built-in programs asks for it again.
- Files that the user changed are kept as `NAME.yours`.
- A worker of its own unpacks and writes, then ends, because WebAssembly never gives memory back. A temporary system has no folder, so there the kernel's worker does it.

**Measured** (Chrome 158, NVMe): first start 8 seconds, later ones 0.4. Firefox's browser storage: 28 seconds the first time. Chrome spends most of it creating 1,428 files, not unpacking.

**The price.** The HTML file grew from 5.5 to 34 MB, and a new folder starts with 107 MB. A temporary system holds them in memory.

**Since then.** Bash, Toybox (ADR 0016) and Python (ADR 0017) joined. The file is 50 MB, a new folder starts with 160 MB in about 2,400 files, and the first start takes 10 seconds.

**Licence.** GNU make is under the GPL. It is a separate program that URE carries and does not link to, and its package contains its source.

**Alternatives.** Unpacking in the background (commands would be missing for the first seconds); one archive file in the folder, read on demand (faster to set up, but headers would not be files that editors and other programs can open).
