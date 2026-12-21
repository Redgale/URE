# ADR 0029: WebView: JavaFX's WebKit, with JavaScriptCore's C loop and collections where the stack can be seen

Status: accepted, 2026-12-20.

**Problem.** `javafx.web`'s `WebView` is WebKit: WebCore lays out and draws pages through JavaFX's own graphics, and JavaScriptCore runs their scripts. OpenJFX carries WebKit in its tree, with ICU 77, libxml2, libxslt and SQLite, and builds it into one library, `libjfxwebkit.so`, with CMake (`PORT=Java`). BlueJ uses `WebView` for its documentation view, its start page and its code completion's documentation. Until now the `javafx` package left it out.

**Decision.**

- WebKit is built by OpenJFX's Gradle build (`-PCOMPILE_WEBKIT=true`), through its CMake, for Linux with a processor that WebKit does not know (`CMAKE_SYSTEM_PROCESSOR=wasm32`), with URE's compilers. WebKit then gives JavaScriptCore its C loop, the interpreter in portable C++ that it keeps for such processors, with 32-bit values (`JSVALUE32_64`). No JIT and no WebAssembly in pages: generating code at run time is not something a WebAssembly module can do without the browser's help. WebKit's code generators need Ruby with YAML and GNU gperf on the machine that builds; `crates/xtask/src/host.rs` builds them there from pinned sources (Ruby 3.4.10 with libyaml 0.2.5, gperf 3.3).
- The changes for WebAssembly (`sdk/javafx/ure.patch`):
  - **ICU's data** becomes a C array filled by C23's `#embed`: ICU's tool for this would be built for WebAssembly and could not run where it is built.
  - **WTF:**
    - no `ucontext`: WebAssembly's registers cannot be read;
    - the main thread's stack is the one the C library gives, not one sized by `RLIMIT_STACK`;
    - `gettid()` is used rather than a raw system call;
    - WebAssembly joins double-conversion's list of processors with exact doubles, and simde's portable 16-bit float;
    - two places where `size_t` and `uintptr_t` are `unsigned long` on WebAssembly, as on Darwin;
    - one misspelled macro of the Java port (`ENABLE(CLOOP)`).
  - **JNI's variable arguments.** WebKit's Java port gives Java a resource's 64-bit identifier where Java's method takes an `int`, in three calls (`FrameLoaderClientJava.cpp`). On 64-bit Linux every variable argument takes 8 bytes, so Java gets the low half and nothing moves. In WebAssembly they are packed, so the arguments after it are read from the wrong place: a URL or a content type became a pointer that was not one. It showed as a hang in BlueJ's documentation view. Java now gets the low 32 bits explicitly. All 283 such calls of WebKit's Java port, and those of JavaFX's graphics and media, were checked against their methods' signatures for this; no other was wrong.
  - **SQLite** is built without its write-ahead log and without mapping files into memory, as URE's Python's.
- **Visibility.** The library is built with hidden visibility. Only what Java calls, its `JNIEXPORT` functions, and what WebKit marks for export are visible. wasm-ld makes a library import each visible function it defines inline, so that the loader can choose one copy. Everything visible gave 92,000 imports and 143,000 exports; hidden visibility gives about 4,400 imports and 16,000 exports.
- **Garbage collection.** JavaScriptCore's collector scans the stack conservatively for pointers. In WebAssembly, the values in a function's locals are not in memory, so a scan finds only what the compiler has spilled to the stack in linear memory. A collection started in the middle of an allocation, as JavaScriptCore starts them, could free an object that only a local holds. So on WebAssembly:
  - a collection runs only at a *collection point*: a timer that WebCore starts for each VM (`JSVMClientData`), which fires from the event loop with nothing below it that holds a cell, and only when no JavaScript is running there, as there would be in a nested event loop;
  - a collection asked for anywhere else, by an allocation, by a script or by WebCore, waits for the next point, which is scheduled at once, or 100 ms later if JavaScript is running;
  - JavaScriptCore's own GC timers are WTF `RunLoop` timers, which never fire in JavaFX's port, on Linux too. That is why the point is WebCore's;
  - the collection runs synchronously on the VM's thread: the collector thread would have to stop that thread to scan it, and URE cannot stop a thread from another. `Thread::suspend` stops the program with a message rather than hang, should anything ask for it.
  The C loop's own stack, JavaScript's frames, is memory that the collector scans whole; when no script runs it is empty.
- **URE's C library:**
  - adds Linux's coarse clocks;
  - adds `sched_getscheduler` and the other scheduling calls, as Linux answers a user without privileges (the ordinary policy, no real time);
  - adds `prctl`'s thread names;
  - reports its memory as 4 GiB less a page. With a full 4 GiB, a program that multiplies the pages by their size in a 32-bit `long`, as WebKit's `ramSize` does, got 0, and JavaScriptCore sized its heap by that.
- **URE's Java has `jdk.jsobject` again**, as Linux's JDK 25 has. It was left out of URE's Java as if it were JavaFX's. Since JavaFX 24 it is both: JavaFX's directory has a copy for its module path, and the JDK's is what a program with JavaFX on its class path, such as BlueJ, finds `netscape.javascript.JSObject` in. Without it, WebKit's DOM classes could not load, and WebKit kept a null class, which hung the next call.
- The compiler wrapper drops the libraries that WebKit links on Linux and that are in `java` in URE (the JVM, `-lrt`, `-lpthread`, `-ldl`), and GNU ld's options that wasm-ld lacks (`--no-undefined`, version scripts). It keeps all of the data of the programs that WebKit's build reads for offsets and never runs.

**Tests.** `tests/browser/javafx.test.mjs`, in both builds:
- `jfxwebkit` loads with the other native libraries.
- `Web.java` loads a page from the folder: CSS with a gradient, borders and rounded corners, a web font, an image, and a script that writes into it. Its snapshot has the same pixels as JavaFX 27 on Linux (`linux-web.png`, from `reference.mjs`).
- `Script.java` prints what it prints with JavaFX 27 on Linux:
  - values of every kind from `executeScript`;
  - `JSObject` calls both ways, and a script's exception as a `JSException`;
  - a Java object called by the page and by an `onclick`;
  - `alert` to `setOnAlert`;
  - the DOM changed from Java and from JavaScript, each seeing the other's change;
  - 5,000 MB of buffers made and dropped in turns of the event loop, more than WebAssembly's 4 GB can hold, while 10,000 objects that the page keeps are all still there.
- `DomEdit.java`, with JavaFX on the class path as BlueJ runs it and `-Xcheck:jni`, adds links to a javadoc-like page from Java when its document arrives, and a click on one reaches Java, as on Linux.
`tests/browser/unix.test.mjs`: the clocks, scheduling, thread names and memory sizes from C.

**Limits.**
- JavaScript is interpreted, by the C loop, with no JIT: `Web.java` takes about 40 s with the JVM's start, and `Script.java` about 37 s.
- A script that never returns to the event loop is never collected while it runs: its garbage grows until it returns, or until memory runs out.
- The library is 149 MB, most of it code and ICU's data, and its symbol names are kept.
- Not yet tried: links and forms, `localStorage` and other storage, workers, `WebEngine.print`, media in pages, HTTPS. A page's own WebAssembly does not run.

**Alternatives.**
- The browser's own engine in an `<iframe>` over the window: it would not be JavaFX's `WebView`. Its DOM is not reachable from Java through `JSObject`, and it draws outside JavaFX's scene, so snapshots, effects and transforms would not apply.
- Precise collection, from a shadow stack of the values that WebAssembly locals hold. Binaryen's `--spill-pointers` spills only pointer-sized values, and a `JSValue` is 64 bits.
- Collecting at allocations as on Linux, with the risk above: a crash only some pages would show, and not reproducibly.
