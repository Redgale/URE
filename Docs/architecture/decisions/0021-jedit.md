# ADR 0021: jEdit is the Java desktop application, as its project releases it

Status: accepted, 2026-12-19.

**Problem.** Guide phase 8 asks for a real desktop application in URE: its own code or a faithful port, opening and saving real projects, an editing and build workflow, its windows under URE's desktop, the user's code in a window of its own, several applications at once. The user asked for jEdit first, then JavaFX so that BlueJ runs.

**Decision.**

- jEdit 5.7.0, the current release, which needs Java 11 or later. It is Java bytecode only, so the release that jEdit's project publishes on SourceForge runs unchanged on URE's Java: nothing is ported or rebuilt. The package takes `jedit-5.7.0-noarch-1sao.tgz` from the project's release folder, pinned by SHA-256. Its `jedit.jar` is byte for byte that of the project's `.deb`, and the SHA-1 of each download is the one SourceForge lists.
- The build workflow is jEdit's own: the Console plugin 5.1.4, with ErrorList 2.4.0, which Console needs, from the jEdit plugins project, pinned the same way. Console's system shell starts programs as processes, so programs such as `javac` and `java` (the tested ones) run from jEdit and their output shows in the Console. Windows that the user's program opens are URE windows of their own.
- jEdit's other side, its server, works as on Linux: `jedit FILE` in a terminal opens the file in the running jEdit, through a socket on 127.0.0.1, and `jedit -run=SCRIPT` runs a BeanShell script in it. The tests use such scripts to read what jEdit shows.
- The package installs jEdit in `/usr/share/jEdit`, as Linux packages do, with the plugins in its `jars` folder, `/usr/bin/jedit`, and a shortcut in `/usr/share/applications` for the programs menu. It needs the `java` package.
- Left out: `doc/api`, 25 MB of API documentation for plugin writers, which jEdit's Help does not use. The Plugin Manager is there, but could not download plugins when this was decided. URE has a network since ADR 0033; plugin downloads have not been tried.
- What jEdit needed was fixed in URE, not in jEdit. In Java: `SystemTray`, `Desktop`, `Taskbar` and `SplashScreen` say that they are not there instead of failing; text is shaped by HarfBuzz through JNI, since Java 25's FFM path needs a native linker that the interpreter does not have; the time zone is the browser's. In URE's files: a name ending in `~`, which Chrome refuses and jEdit gives its backups, is stored as other refused names are.

**What jEdit does on Linux too.** These were checked against jEdit 5.7.0 on Temurin 25 under X, and are not URE's: with a new profile, the Console closes again as it first opens, and a second click opens it; Console 5.1.4 shows javac's errors but does not put them in ErrorList.

**Limits.** jEdit starts slowly under the interpreter (see the matrix for the time). It has no clipboard shared with other programs, and none of what ADR 0020 lists as missing from Java windows.

**Alternatives.**

- Building jEdit from its sources with Ant. The result is the same bytecode; Ant would fetch its dependencies from the network at build time, and the release would not be the one that jEdit's users have.
- Another Swing application (NetBeans, Eclipse with SWT, SQuirreL). NetBeans and Eclipse are far bigger and Eclipse needs SWT's native code; jEdit is the one the user asked for.
- A build step of our own in jEdit (a macro that runs `javac`). Console is how jEdit users build.
