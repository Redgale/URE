# ADR 0046: `/dev/dsp`, sound for unmodified Linux programs

**Status:** accepted, 2026-12-23. Builds on ADR 0026 (sound) and ADR 0032 (Linux programs).

**Context.** Programs written for URE play sound with `ure_sound_…`. Programs written for Linux know ALSA, PulseAudio, PipeWire, or the older OSS. The first three are large libraries, with a server or with a kernel interface that shares memory with the card. OSS is a file, `/dev/dsp`, with `write` and a few `ioctl` requests; SDL and many other programs and libraries still have it built in.

**Decision.** The kernel has the device `/dev/dsp`. It keeps what a program asks for (rate, channels, 8 or 16 bits, how the buffer is divided) and begins one of ADR 0026's sounds with the first write. Asking for something else later ends that sound, and the next write begins another. `crates/runtime/src/linux.rs` translates OSS's requests to one request of the kernel, `Req::Dsp`, whose answer is always the whole state.

- A wish that cannot be had gives the nearest that can, and the program is told, as OSS does.
- The buffer has the parts that were asked for, but never less than a tenth of a second: the browser's page tells of what was heard only when a piece ends, and a smaller buffer would have gaps.
- There is no microphone: opening the device only to read gives `ENXIO`. Opened for both, it plays, and reading gives `EBADF`.
- SDL is built with its OSS driver.

**Limits.** No memory shared with the card (`mmap`), no mixer (`/dev/mixer`), no recording, only for programs built for Linux. ALSA's library could later be made to use this device by a plugin of its own; PulseAudio and PipeWire are not there.
