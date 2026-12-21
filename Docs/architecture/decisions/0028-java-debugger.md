# ADR 0028: Debugging Java: JVMTI in Zero, JDWP over URE's local sockets

Status: accepted, 2026-12-20.

**Problem.** BlueJ runs the user's code in a second JVM and drives it through JDI: it creates objects, calls their methods, stops at breakpoints, steps and shows variables and the call stack. `jdb`, IDEs and Maven's surefire debugging work the same way. JDI talks JDWP to an agent in the debugged JVM, and the agent uses JVMTI. URE's `java` left JVMTI out (`-jvmti,-services`) and the modules `jdk.jdi`, `jdk.jdwp.agent` and `jdk.attach`.

**Decision.**

- HotSpot is built with the `jvmti` and `services` features (JVMTI needs services). Zero's interpreter already has breakpoints, single steps, interpreter-only mode, frame pops and early returns under JVMTI; nothing in URE replaces them.
- `jdk.jdi`, `jdk.jdwp.agent` and `jdk.attach` (which `jdk.jdi` requires) join the runtime image, and `jdb` joins the JDK's commands. URE's `java` is one static program (ADR 0019): the JDK's static build links `libjdwp` and `libdt_socket` into it, finds the agent of `-agentlib:jdwp` as `Agent_OnLoad_jdwp` and its transport `jdwpTransport_OnLoad` in the program itself. No library is loaded.
- The socket transport, `dt_socket`, uses URE's local TCP sockets: the debugger listens on `127.0.0.1` and the program connects to it (BlueJ's way, and `jdb`'s with its default launcher), or the other way round with `server=y`.
- Suspending a thread is a handshake that the thread performs itself at its next safepoint check, so it fits threads that take turns (ADR 0018): a suspended thread waits on a monitor, and the others, the agent's among them, run.
- One fix in Zero: `vframe::sender` took a frame without a pc for an empty one, and every interpreted frame of Zero has no pc, so JVMTI saw only the top frame (a debugger showed `add` but not `main` under it). For Zero an empty frame is one without a `ZeroFrame`. Java's own stack traces walk frames another way and were right before.
- URE's C library gains `if_nametoindex`, `if_indextoname`, `if_nameindex` and `if_freenameindex`, which `dt_socket` uses for IPv6 scope names: URE has one interface, the loopback `lo`, index 1, as on Linux. `<net/if.h>` moves from Java's headers to the C library's.
- The attach mechanism stays off (`DisableAttachMechanism` is true by default): untested in URE, and its tools, `jcmd` and `jconsole`, are left out. Its listener's peer check is left out for URE, whose sockets carry no credentials.

**Tests.** `tests/browser/java.test.mjs`, in both builds: a debugger written as BlueJ's (JDI listening, the program started with `-agentlib:jdwp` connecting to it) stops at a breakpoint twice, shows the frames and variables, calls a method in the stopped program, steps into a method and out again; what it prints is what it prints with Temurin 25 on Linux. `jdb` in the terminal stops at a deferred breakpoint, shows locals, prints a method call's result, steps, shows the stack with two frames, clears the breakpoint and lets the program end. `tests/browser/unix.test.mjs`: a C program's interface names.

**Limits.** Interpreted only, as all of URE's Java: the JDI test takes about 27 seconds in all, starting two JVMs and compiling the debugger from source. Only what the tests show is claimed: watchpoints, frame pops, early returns, redefining classes, `jdb` attaching by process id and the shared-memory transport (Windows only) are untested or absent. No `java.instrument`, so no Java agents that change classes. No serviceability agent (`jhsdb`).

**Alternatives.** A debugger of our own inside the interpreter: BlueJ and every IDE speak JDWP, so it would have to speak it too. Loading `libjdwp.so` as a library: the static program already contains HotSpot and the C library that the agent needs, and JDK 25 supports agents linked in statically.
