# ADR 0030: BlueJ is the release that its project publishes

Status: accepted, 2026-12-21.

**Problem.** The user asked for JavaFX so that BlueJ runs in URE (plan `2026-12-19-javafx.md`). BlueJ needs a Java with JavaFX, a WebView for its classes' documentation, and a debugger that controls a second Java over JDWP. Steps 1 to 12 of the plan brought those; this decision is about BlueJ itself.

**Decision.**

- BlueJ 6.0.1, the current release. Its project publishes a generic installer for any system with Java and JavaFX, `BlueJ-generic-6.0.1.jar`, on GitHub; the package takes it pinned by SHA-256. That file is byte for byte the one the user gave (`reference/bluej`). BlueJ is Java bytecode, so nothing is ported or rebuilt.
- The installer holds `bluej-dist.jar`, which it unpacks into the folder the user picks and then writes a `bluej` script. The package does the same at build time: `bluej-dist.jar` unpacked in `/usr/share/bluej`, the folder of BlueJ's Debian package, laid out as the installer lays it out, and `/usr/bin/bluej` with the command that the installer writes for Linux (its `installer.props`), with URE's JavaFX in `/usr/share/openjfx`. A shortcut in `/usr/share/applications` puts BlueJ in the programs menu. It needs the `java` and `javafx` packages.
- What BlueJ needed was fixed in URE, not in BlueJ: JDWP and JDI (ADR 0028), WebKit (ADR 0029), and in that, JNI calls whose arguments were misplaced on wasm32, and the `jdk.jsobject` module that URE's Java had left out.
- BlueJ's settings and log go to `~/.bluej` in the user's folder, as on Linux.

**Limits.** URE had no network when this was decided and has one since ADR 0033: BlueJ's research participation (which it asks about at first start), its check for updates, its submitter and Git with remotes have not been tried over it. BlueJ starts slowly under the interpreter, and compiles slowly (see the matrix for the times).

**Open problem.** In automated runs, screenshots that the test takes over Chrome's DevTools protocol while BlueJ opens its editor make BlueJ's next compile keep no classes, without any message. This happened every time it was tried (five runs), from the editor's Compile and from the main window's. The page receives the click, and BlueJ's compile action runs; then BlueJ's compiler thread is idle and no class file is written. Blocking the page's main thread as long instead does not do it, nor do screenshots with a small JavaFX program that has a button. Its cause is not known. People using URE take no such screenshots, but the cause may have other triggers, so it stays open. The test waits rather than looks until the class is compiled.

**Alternatives.**

- Building BlueJ from its source, which the user also gave. Its Gradle build fetches dependencies from the network, and the result would not be the release BlueJ's users have.
- BlueJ's Debian package. It is the same bytecode, but the one released bundles a JDK for x86-64 Linux in `/usr/share/bluej/jdk`, which URE cannot run, and its script starts that.
- Greenfoot, from the same project. The user asked for BlueJ.

**Tests.** `tests/browser/bluej.test.mjs`, in both builds: BlueJ from the programs menu, a new project, a class made with New Class, written in the editor and compiled, an object on the bench and a method called on it, a breakpoint that stops it in the debugger, the terminal window's text saved through the desktop's file chooser, and the editor's documentation view: javadoc's page in the WebView, with the links that BlueJ adds to it from Java, one of which takes the editor back to the method's source.
