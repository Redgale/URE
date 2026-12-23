# ADR 0045: one clipboard for programs, the desktop and the browser

Status: accepted, 2026-12-22.

**Problem.** Programs in URE had no clipboard. Swing and JavaFX kept one inside each program, X11's programs one inside the X server, and only the terminal and the Text Editor used the browser's.

**What browsers allow.** A page may put text on the computer's clipboard mostly after the user did something. It may read it only when the user pastes, or after the user allowed it in a dialog.

**Options.** A system call of its own, or a file. X11's selections as URE's own model were ruled out: they need the program that copied to stay.

**Decision.** `/dev/clipboard`, a device in the kernel that has one text.

- Reading from the start gives the text that is there now. What is written becomes the text when the file is closed, so nobody pastes half of it. `poll` and `epoll` report a text that this descriptor has not read. Every language and the shell can use it: `ls > /dev/clipboard`.
- **Outwards:** what a program copies goes to the browser's clipboard too, if the browser allows it at that moment.
- **Inwards:** what was copied outside comes when the user pastes in URE. A key that pastes (Ctrl+V, Ctrl+Shift+V, Shift+Insert) waits up to 100 ms for the browser's paste event, so the program finds the text when it gets the key. URE never asks for permission to read the clipboard. If the user gave it before, for the terminal's Paste menu, URE also looks when its page gets the focus.
- If the browser refused a program's text, the next Ctrl+V brings the browser's old text. URE knows that one and keeps the newer.
- **X11:** the server owns the selection `CLIPBOARD` while the text is URE's. When a program takes the selection, the server asks for its text at once, also in pieces (`INCR`), so the text stays when the program ends. `PRIMARY`, the middle button's, stays inside X.
- **Java:** AWT's and JavaFX's system clipboards read and write the device. Other kinds of data stay inside the program.

**Limits.** Text only, at most 16 MiB. A program that pastes from a menu gets what URE knows, which may be older than what was copied outside. Any program that the user starts can read the text, as on Linux.

**Tested.** `crates/kernel/tests/clipboard.rs`; `tests/browser/clipboard.test.mjs`, in both builds.
