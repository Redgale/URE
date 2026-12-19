# ADR 0021: jEdit is the Java desktop application, as its project releases it

Status: accepted, 2026-12-19.

**Problem.** Guide phase 8 asks for a real desktop application in URE: its own code or a faithful port, opening and saving real projects, an editing and build workflow, its windows under URE's desktop, the user's code in a window of its own, several applications at once. The user asked for jEdit first, then JavaFX so that BlueJ runs.

**Decision.**

- jEdit 5.7.0, the current release, which needs Java 11 or later. It is Java bytecode only, so the release that jEdit's project publishes on SourceForge runs unchanged on URE's Java: nothing is ported or rebuilt. The package takes `jedit-5.7.0-noarch-1sao.tgz` from the project's release folder, pinned by SHA-256. Its `jedit.jar` is byte for byte that of the project's `.deb`, and the SHA-1 of each download is the one SourceForge lists.
- The build workflow is jEdit's own: the Console plugin 5.1.4, with ErrorList 2.4.0, which Console needs, from the jEdit plugins project, pinned the same way. Console's system shell runs commands through `ProcessBuilder`, so `javac`, `java`, `mvn` and `make` run from jEdit, and compiler errors go to ErrorList as on Linux. Programs that the user's code opens get windows of their own.
- The package installs jEdit in `/usr/share/jEdit`, as Linux packages do, with the plugins in its `jars` folder, `/usr/bin/jedit`, and a shortcut in `/usr/share/applications` for the programs menu. It needs the `java` package.
- Left out: `doc/api`, 25 MB of API documentation for plugin writers, which jEdit's Help does not use. The Plugin Manager is there but finds no plugins, as programs in URE have no network; its error says so.
- What jEdit needed from URE's Java was fixed in Java, not in jEdit: `SystemTray`, `Desktop`, `Taskbar` and `SplashScreen` say that they are not there instead of failing, and Java's time zone is the browser's.

**Limits.** jEdit starts slowly under the interpreter (see the matrix for the time). It has no clipboard shared with other programs, and none of what ADR 0020 lists as missing from Java windows.

**Alternatives.**

- Building jEdit from its sources with Ant. The result is the same bytecode; Ant would fetch its dependencies from the network at build time, and the release would not be the one that jEdit's users have.
- Another Swing application (NetBeans, Eclipse with SWT, SQuirreL). NetBeans and Eclipse are far bigger and Eclipse needs SWT's native code; jEdit is the one the user asked for.
- A build step of our own in jEdit (a macro that runs `javac`). Console is how jEdit users build.
