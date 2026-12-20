# ADR 0026: Sound is a descriptor that programs write PCM to

Status: accepted, 2026-12-20.

**Problem.** Programs need to play sound: JavaFX's `AudioClip` and `MediaPlayer` (through GStreamer), Java Sound, and C programs (SDL, OpenAL and ALSA programs, games). In the browser only the page can play sound: `AudioContext` does not exist in workers. Programs also need to keep time with what is heard, or video runs ahead of its sound and a program that writes a minute of sound fills memory in a second.

**Decision.**

- `ure_sound_open(rate, channels, format)` returns a descriptor. Formats are 16-bit integers and 32-bit floats, interleaved, little-endian: what ALSA programs use most. 8,000 to 192,000 frames a second, 1 to 8 channels.
- Programs `write` PCM to it, as to Linux's old `/dev/dsp`. A write waits while more than a quarter of a second is waiting to be heard, so programs keep the pace of the page's sound clock, not their own. A write that does not fit takes what fits and says how much, as a pipe does. `poll` reports the descriptor writable when there is room, and `O_NONBLOCK` makes a full one fail with `EAGAIN`. A part of a frame is kept until the rest comes.
- `ure_sound_control(sound, what, value)`: how many frames are written but not yet heard (for `snd_pcm_delay` and keeping video in step), waiting until all is heard (drain), throwing away what is waiting (drop), and pausing. Two imports in `ure.h`; nothing to link.
- Closing does not cut the sound off: what was written is still heard. Drop first to stop at once.
- The kernel only counts: frames sent, frames the page reports heard. Each drop starts a new count, so reports about thrown-away sound are ignored. The PCM goes to the page in the kernel's usual messages; at 48,000 stereo frames a second that is 192 KB a second, which needs no special path.
- The page gives each sound its own `AudioContext` and makes each piece a buffer at the program's rate (the browser converts it to the speakers'), scheduled right after the previous one. A piece reports itself heard when it ends. Pausing suspends that context. If the browser will not start sound before the user has touched the page, pieces still report themselves heard after their length, so programs keep time silently, and sound starts at the user's next click or key.
- Next: a GStreamer audio sink for URE in JavaFX's media, as JavaFX has one for each system it runs on (ALSA's on Linux); a `GstAudioSink` needs seven functions, while `alsasink` probes devices through dozens of ALSA's. Later, a small `libasound` (ALSA's PCM functions) over these two calls for Java Sound and SDL.

**Tests.** `crates/kernel/tests/kernel.rs` (`sound_keeps_the_pace_of_what_is_heard`): pacing, parts of frames, `poll`, `O_NONBLOCK`, drain, drop, pause, close, the limit of 16. `tests/browser/toolchain.test.mjs`, in both builds: a C program writes a second of a 440 Hz stereo tone as fast as it may; its writes take as long as the sound, it is never more than a quarter of a second ahead, and the page starts 48,000 frames of two channels at 440 Hz with each channel's loudness; where the browser never starts sound, the same program still takes its time and ends.

**Limits.** Output only: no microphone (it needs the page to ask for permission and the user to agree each time). No mixer or per-program volume in the desktop yet; programs set their own. The quarter of a second ahead is latency: fine for media and games' effects, too much for playing an instrument. At most 16 sounds per process, as windows.

**Alternatives.** An `AudioWorklet` with a ring buffer in shared memory: lower latency, but `ure.html` has no shared memory, the worklet's script needs a `blob:` URL the page's security policy would have to allow, and it would be a second way for data to reach the page. Pacing by the program's clock instead of the page's: drifts, and does not know when the browser is not playing. Emulating ALSA's kernel interface (`/dev/snd`, its `ioctl`s): WASI has no `ioctl`, and every program uses `libasound` anyway.
