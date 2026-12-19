# Phase 7, part 2: Java windows, Maven

Guide phase 7 asks for a declared GUI subset, several Java windows under URE's window manager, Maven or Gradle sample projects, and the JNI gaps written down. ADR 0020 has the design.

- [x] 1. `java.desktop` for WebAssembly, with DejaVu fonts: Java 2D, fonts, ImageIO. Tested by `pictures` in `tests/browser/java.test.mjs`: the same pixels as Linux for shapes, text, PNG and JPEG.
- [x] 2. `UreToolkit` with a window: a Swing `JFrame` shows its picture in a URE window; closing it runs `WINDOW_CLOSING`. Test: a window opens with the size asked, and its pixels are those Swing drew.
  - The toolkit is OpenJDK's `sun.lwawt`, which only macOS builds; the package build copies it into the Unix sources, and the patch changes what was macOS's. AWT's own buttons, lists and text fields come with it, drawn by Swing.
  - A picture is shown while graphics are taken, and once more after the event that drew: Swing's first paints take longer than any fixed time under the interpreter.
- [x] 3. Input: the pointer (press, release, click, drag, wheel), keys and typed text, focus. Test: a button is clicked and a text field typed into, through the page, and the program prints what it got.
- [x] 4. Resizing, dialogs, several windows at once, `Canvas` with its own drawing thread. Test: two frames and a modal dialog.
- [ ] 5. Maven: a sample project built offline, with the plugins in a local repository that the package carries. Test: `mvn -o package` and the jar runs.
- [ ] 6. JNI and the native parts that are missing, in the compatibility matrix; whole suite; merge.
