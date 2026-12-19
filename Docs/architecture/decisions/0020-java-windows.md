# ADR 0020: Java windows are URE windows, drawn by Java 2D

Status: accepted, 2026-12-19.

**Problem.** AWT and Swing need a toolkit. OpenJDK's Linux toolkit talks to an X server, which URE does not have and cannot have without emulating one. Programs in URE get windows as descriptors that show RGBA pictures and deliver events (ADR 0008).

**Decision.**

- `java.desktop` is built for WebAssembly, without the X11, CUPS, fontconfig and ALSA parts. Java 2D draws in software, with the JDK's own loops, so pictures are the same as on Linux.
- Fonts are DejaVu, in the JDK's `lib/fonts`, and named as the logical fonts in `lib/fontconfig.properties`. `sun.font.UreFontManager` reads that table instead of asking fontconfig.
- The toolkit, `sun.awt.ure.UreToolkit`, is chosen when `os.name` is `wasi`. It is OpenJDK's lightweight toolkit, `sun.lwawt`, which only the macOS build uses: the package build copies those classes into the Unix sources, and `sdk/java/ure.patch` takes out what was macOS's (full screen, Metal and OpenGL surfaces, the screen's insets). So AWT's own buttons, lists, text fields and menus come with it, drawn by Swing as on macOS; the tests use Swing's and AWT's `Canvas`.
- A top-level `Frame`, `Dialog` or `Window` is one URE window. It paints into a picture in Java's memory. The picture is shown while Java is drawing, at most every 100 ms, and once more after the event that drew it has been handled: under the interpreter, Swing's first paint takes longer than any fixed wait.
- One thread waits on all windows with `poll` and turns their events into AWT events: keys from the place on the keyboard (`KEY_PRESSED`, `KEY_RELEASED`) and typed text (`KEY_TYPED`), pointer events with click counts and popup triggers, the wheel, focus, close and resize. A modal dialog blocks the input of the windows below it.
- URE places and decorates windows, so Java's insets are 0, and a window's position is where URE put it. The screen is 1920 by 1080 at scale 1.

**Limits.** No clipboard between programs (the clipboard is the program's own), no drag and drop, no `FileDialog`, no printing, no tray, no sound, no `Robot`, and the pointer's shape does not change. Swing's look is Metal. Programs start slowly, as the interpreter loads Swing's classes: about 15 s to a first window.

**Alternatives.**

- An X server in URE (a WebAssembly X server, for example). It would be a second window system, and every Java program would pay for X's protocol on top of it.
- A new toolkit written for URE. `sun.lwawt` already does what such a toolkit needs, for windows that are only pictures.
- Caciocavallo, which made AWT toolkits from Swing for JDK 8 to 17. It is not maintained for JDK 25, and its parts for windows still need a backend like this one.
- Drawing commands from Java to the page. The page would need its own Java 2D. Pictures need nothing new in URE.
