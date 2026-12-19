# ADR 0020: Java windows are URE windows, drawn by Java 2D

Status: proposed, 2026-12-19.

**Problem.** AWT and Swing need a toolkit. OpenJDK's Linux toolkit talks to an X server, which URE does not have and cannot have without emulating one. Programs in URE get windows as descriptors that show RGBA pictures and deliver events (ADR 0008).

**Decision.**

- `java.desktop` is built for WebAssembly, without the X11, CUPS, fontconfig and ALSA parts. Java 2D draws in software, with the JDK's own loops, so pictures are the same as on Linux.
- Fonts are DejaVu, in the JDK's `lib/fonts`, and named as the logical fonts in `lib/fontconfig.properties`. `sun.font.UreFontManager` reads that table instead of asking fontconfig.
- A new toolkit, `sun.awt.ure.UreToolkit`, is chosen when `os.name` is `wasi`. A top-level `Frame`, `Dialog` or `Window` is one URE window. The window paints into a picture in Java's memory, and the toolkit shows it once the event that drew it has been handled. Everything inside a window is lightweight: Swing as it is, and AWT's `Canvas` and `Panel` as areas of their window.
- One thread waits on all windows with `poll` and turns their events into AWT events: keys from the place on the keyboard (`KEY_PRESSED`, `KEY_RELEASED`) and typed text (`KEY_TYPED`), pointer events with click counts, the wheel, focus, close and resize.
- URE places and decorates windows, so Java's insets are 0, and a window's position is where URE put it.

**Limits.** No native AWT buttons, lists, text fields or menus (Swing has its own), no clipboard between programs, no drag and drop, no printing, no tray, no sound, no robots. Swing's look is Metal. Programs start slowly, as the interpreter loads Swing's classes.

**Alternatives.**

- An X server in URE (a WebAssembly X server, for example). It would be a second window system, and every Java program would pay for X's protocol on top of it.
- Caciocavallo, which made AWT toolkits from Swing for JDK 8 to 17. It is not maintained for JDK 25, and its parts for windows still need a backend like this one.
- Drawing commands from Java to the page. The page would need its own Java 2D. Pictures need nothing new in URE.
