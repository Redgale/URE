# ADR 0022: JavaFX, all of it, built for URE

Status: accepted, 2026-12-19.

**Problem.** BlueJ is a JavaFX program, and the user asked for the whole of JavaFX: its controls, FXML, Swing interop, media and the WebView. BlueJ uses most of it: every editor holds a `WebView` for the class's documentation, help and tutorials are web pages, the Stride editor plays sounds, and its object bench runs Swing code in a JavaFX window. JavaFX on Linux needs GTK, OpenGL, fontconfig, Pango, GStreamer and WebKit compiled for the machine. URE has none of them and emulates no machine.

**Decision.**

- OpenJFX 27 (tag `27-ga` of `openjdk/jfx`), which needs Java 25, pinned by SHA-256. It is built by its own Gradle build, whose wrapper and dependencies are pinned by hash in the source tree (`gradle/wrapper`, `gradle/verification-metadata.xml`). URE adds a target to it, `buildSrc/ure.gradle`, as JavaFX has one per platform. That target compiles every native library of JavaFX for WebAssembly with URE's compilers, from JavaFX's own source lists. The changes are in `sdk/javafx/ure.patch`, as the JDK's are in `sdk/java/ure.patch`.
- The native libraries stay separate files, `lib*.so` in the format of LLVM's dynamic linking, loaded by `System.loadLibrary` as on Linux. So `java` becomes a program that loads libraries and shares its C library with them (ADR 0017), and the `javafx` package does not change the `java` package. Linking them into `java` instead would make every Java program, `javac` included, carry WebKit.
- Threads take turns in one instance (ADR 0018), so libraries work with threads. Thread-local variables of libraries, which all threads shared until now, get a copy per thread, as WebKit and GStreamer need.
- Windows: a new Glass platform, `com.sun.glass.ui.ure`, chosen when `os.name` is `wasi`, as AWT's `UreToolkit` is. It is built like JavaFX's own headless platform, in Java, with URE windows for stages. Drawing is Prism's software pipeline (`prism.order=sw`), whose pictures are shown with `window_present`, the same as AWT's. No GPU: URE windows have none.
- Menus, lists of combo boxes, tooltips and context menus are separate windows in JavaFX, without borders, placed next to their owner, and often transparent. URE windows get that: popup windows that belong to another, positions chosen by the program, transparent pixels and pointer shapes. ADR 0023 will describe it; Swing's heavyweight popups use it too.
- Fonts: DejaVu, the JDK's, found through JavaFX's own support for systems without fontconfig (`EmbeddedFontSupport`). Glyphs come from FreeType and text is shaped by HarfBuzz, JavaFX's path without Pango.
- Pictures: `javafx_iio` with its own JPEG library; PNG, GIF and BMP are read in Java.
- Media: GStreamer as JavaFX bundles it (`gstreamer-lite`) and `jfxmedia`. Sound needs an audio output in URE, which does not exist yet, so it gets its own ADR.
- Web: WebKit as JavaFX ports it, with JavaScriptCore as an interpreter only (its C loop, no code made at run time), and the ICU, libxml2, libxslt and SQLite in JavaFX's tree. Its network goes through Java, so pages from files and `jar:` work; programs in URE have no network.
- The package `javafx` puts the SDK in `/usr/share/openjfx` as Gluon's SDK lays it out: `lib` with the modules' jars and the libraries. Programs use `--module-path /usr/share/openjfx/lib`, or the class path as BlueJ does.

**Left out.** `javafx.swt`, as SWT has no URE port. Prism's OpenGL and Direct3D pipelines, GTK's Glass and Monocle, which need what URE does not have.

**Limits** will be measured and written in the matrix: everything is interpreted, so JavaFX starts slowly and animations run at a few pictures per second; JavaScript in the WebView is interpreted twice over.

**Alternatives.**

- Linking JavaFX's libraries into `java`: simplest to load, but every Java program would grow by WebKit's size.
- JavaFX's prebuilt jars from Maven Central with only the native libraries built here: the jars hold Glass for GTK and not URE's, and URE's platform would have to be a second jar in the same packages.
- A WebView drawn by the browser itself, in a frame over the window: it would not be JavaFX's `WebEngine`, whose DOM BlueJ edits from Java, and a page inside the picture cannot be clipped, scaled or covered by JavaFX's own nodes.
- Building JavaFX without Gradle, from lists of our own: the build generates sources (shaders for the software pipeline, among them) with tools that its Gradle build already runs.
