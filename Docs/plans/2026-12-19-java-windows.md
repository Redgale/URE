# Phase 7, part 2: Java windows, Maven

Guide phase 7 asks for a declared GUI subset, several Java windows under URE's window manager, Maven or Gradle sample projects, and the JNI gaps written down. ADR 0020 has the design.

- [x] 1. `java.desktop` for WebAssembly, with DejaVu fonts: Java 2D, fonts, ImageIO. Tested by `pictures` in `tests/browser/java.test.mjs`: the same pixels as Linux for shapes, text, PNG and JPEG.
- [x] 2. `UreToolkit` with a window: a Swing `JFrame` shows its picture in a URE window; closing it runs `WINDOW_CLOSING`. Test: a window opens with the size asked, and its pixels are those Swing drew.
  - The toolkit is OpenJDK's `sun.lwawt`, which only macOS builds; the package build copies it into the Unix sources, and the patch changes what was macOS's. AWT's own buttons, lists and text fields come with it, drawn by Swing.
  - A picture is shown while graphics are taken, and once more after the event that drew: Swing's first paints take longer than any fixed time under the interpreter.
- [x] 3. Input: the pointer (press, release, click, drag, wheel), keys and typed text, focus. Test: a button is clicked and a text field typed into, through the page, and the program prints what it got.
- [x] 4. Resizing, dialogs, several windows at once, `Canvas` with its own drawing thread. Test: two frames and a modal dialog.
- [x] 5. Maven: a sample project built offline, with the plugins in a local repository that the package carries. Test: `mvn clean install`, its JUnit test, and the jar runs.
  - The repository is what Maven 3.10.3 downloads for the example on Linux, built by the package build itself and checked against `sdk/maven/repository.txt`, every file with its hash. Maven Central's own SHA-1 files came with it, and all matched.
  - Surefire's forked JVM needs `java.lang.management`: the JDK keeps `java.management` and HotSpot's `management` feature now.
  - Java put temporary files in `/var/tmp`, which URE does not have, as URE's `stdio.h` had no `P_tmpdir`; it is `/tmp` now, as in glibc and musl.
  - `cp -r` from coreutils complained about every directory: Rust's wasi-libc answers `chmod` with ENOSYS, and filetime has no WASI code, so `cp -p` panicked. coreutils is linked with a `chmod` that behaves as URE's C library's, and filetime gets its WASI functions from std.
- [x] 6. JNI and the native parts that are missing, in the compatibility matrix; whole suite; merge. Browser suite 377/377, `cargo test` 177, clippy clean, OpenJDK's subset 215/220 in each build, as before.
