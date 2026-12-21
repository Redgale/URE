# ADR 0031: Programs made for older Java run as they are

Status: accepted, 2026-12-21.

**Problem.** BlueJ is slow in URE, and the user asked for DrJava (`drjava-stable-20120818-r5686.jar`, DrJava's last stable release, published in 2012), to run as the jar it is, without a URE package. Its window opened at once with `java -jar`; three things did not work, all because DrJava was made for Java 5 to 7 on an ordinary system, not because of anything in DrJava:

- Its Interactions pane starts a second Java with `-Xnoagent`. That option did nothing since JDK 1.2, JDK 22 deprecated it, and later JDKs refuse it: URE's Java 25 would not start (`Unrecognized option: -Xnoagent`), so the pane said that the JVM failed to start. A JDK 25 on Linux does the same.
- Its compiler is Eclipse's of 2010 (3.6, "0.A48"), inside the jar. It reads the platform's classes from the boot class path, which Java 9 dropped; then from the jars in `$JAVA_HOME/lib`, where a JDK 8 had `rt.jar`. Given the classes of a newer JDK, it cannot read them (they use constants of Java 7 and later): every program failed with "The type java.lang.Object cannot be resolved". DrJava also knows the JDK's own `javac`, but only of JDKs that call themselves `1.x`.
- At start it listens on a UDP port for other copies of itself, so that `drjava file` opens the file in the copy that runs. URE had no datagrams, so DrJava asked each time what to do about its "remote control server".

**Decision.** URE gives such programs what they expect of a system, in its Java and its kernel, and none of it is about DrJava:

- URE's Java accepts `-Xnoagent` with JDK 22's warning, as JDK 22 did (`sdk/java/ure.patch`, in HotSpot's `arguments.cpp`).
- `$JAVA_HOME/lib/rt.jar` holds the API of URE's Java as Java 6 class files: the classes of the packages that its modules export, and those they extend, with their public and protected fields and methods and no code (`sdk/java/OldApi.java`, which the java package's build runs on its modules with the JDK of the build, using the ClassFile API). Interfaces keep their abstract methods only, as Java 6 knows no others there and would otherwise ask that default methods be written. Classes compiled against it are Java 6's and run on Java 25. The file is 3.9 MB; a JDK 9 or later does not read `lib/rt.jar`, so nothing else changes.
- Datagrams between programs: `SOCK_DGRAM` for `AF_INET` and `AF_INET6`, with `sendto`, `recvfrom`, `connect` to one peer, `poll` and the rest. A datagram goes whole to the socket bound to the port it names, or is lost, as on a network when nobody listens; ports of datagrams are apart from those of connections. Nothing leaves URE, as with its connections (`crates/kernel/src/socket.rs`). Java's `DatagramSocket` and `DatagramChannel` work through URE's C library unchanged. A thread that waits for a datagram lets the others of its program run (ADR 0018), as DrJava's server thread needs.

**Limits.** DrJava's compiler knows Java 6: programs written in it cannot use the diamond, lambdas or anything newer, and the default and static methods of interfaces (such as `List.of` and `Collection.stream`) are not in `rt.jar`. Its Interactions pane runs on Java 25, so what DynamicJava, its interpreter, knows can be used there. `rt.jar` has the API only: a program that loads classes from it to run them gets nothing that runs. Datagrams do not go to `AF_UNIX` paths.

**Alternatives.**

- A DrJava package with its own script: the user asked for the jar to work as it is, which it does; and the three gaps would stay for other programs of that time.
- `rt.jar` with the JDK's own classes: the compiler cannot read them (tried: it fails on `java.lang.String`).
- Making DrJava use URE's `javac`, by a `tools.jar` or by telling it that the JDK is 1.7: it is not, and DrJava's adapters for `javac` 7 use what later JDKs moved.
- A newer Eclipse compiler before DrJava's on the class path, which knows today's Java: that is a different launch of DrJava, and so a package; it can still come later.
- DrJava's last beta (`drjava-beta-20190813-220051`, for Java 8), for lambdas: it runs on no JDK after 8, not only in URE. The `javac` 8 it carries is hidden by the JDK's own `jdk.compiler` module, which has the same packages, and it would read the platform's classes from `sun.boot.class.path`, which Java 9 removed (tried on the host's JDK 25 as well). Setting that property would make other programs think they run on Java 8.
- For today's Java, jGRASP 2.1.0_02 runs unchanged instead: it compiles with the JDK's `javac` (`tests/browser/jgrasp.test.mjs`). Its licence allows no redistribution, so URE does not ship it.

**Tests.** `crates/kernel/tests/sockets.rs` (datagrams between processes: ports, whole datagrams, peeking, connecting, waiting), `tests/browser/unix.test.mjs` (datagrams from C through the C library), `tests/browser/java.test.mjs` (`-Xnoagent`, `rt.jar`'s class files, `DatagramSocket` with a time limit and `DatagramChannel`), and `tests/browser/drjava.test.mjs`, in both builds: the jar that DrJava's project publishes, pinned by SHA-256 (`cargo xtask fixture drjava`), run with `java -jar` with no other window, F5 compiling a class with DrJava's compiler, `java Hi` in the Interactions pane running it, and the pane evaluating an expression.
