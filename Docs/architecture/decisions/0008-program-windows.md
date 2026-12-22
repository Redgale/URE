# ADR 0008: A program's window is a descriptor, and programs draw pictures

Status: accepted, 2026-12-16.

**Problem.** Programs need windows that the desktop manages like its own, from any language, in both builds. In the multithreaded build a program blocks its worker, so it can never receive browser messages such as a transferred canvas.

**Decision.**

- `WindowOpen` returns a descriptor. It works with `poll`, is closed by `close` or when the process ends, and can be inherited. The kernel queues events per window and knows nothing about drawing.
- Programs show complete RGBA pictures (`window_present`). The pixels are copied once out of the program's memory, then handed from worker to worker to the page without further copies. A present waits until the screen has shown the previous picture, which limits programs to the screen's pace. 1920×1080 runs at 60 pictures per second in both builds on the development machine.
- Sizes and pointer positions use the desktop's units. `scale` tells a program how much larger to draw for dense screens; a picture of another size is stretched.
- Pointer events carry the time at which the browser saw them, so that two clicks count as a double click by when they were made and not by when a slow program reads them (since 2026-12-22; JavaFX uses it, AWT still goes by its own clock).
- Keys are reported twice, as in other systems: as a place on the keyboard (USB HID usage, the same numbers as SDL scancodes) and as typed text after dead keys and input methods.
- The program decides what the close button does. If it has not closed after two seconds, a second click offers to stop it.
- C and C++ use `ure.h` (four imports, nothing to link). Rust uses `ure_sys::window`.

**Limits.** No GPU access, clipboard, pointer lock, sound or touch gestures yet. (Popups, owned windows, positions, transparency and pointer shapes came with ADR 0023.) Pictures are invisible to screen readers. At most 16 windows per process. A queue holds 1,024 events; after that only a request to close is kept.

**Alternatives.** Transferring an `OffscreenCanvas` to the program's worker (cannot arrive in a blocked worker); sending pictures through the normal message encoding (four more copies of every picture); drawing commands instead of pictures (a second graphics API to design, and toolkits bring their own).
