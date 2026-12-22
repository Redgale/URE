# ADR 0034: Java's hot methods become WebAssembly

**Status.** Accepted, 2026-12-22. Extends ADR 0019.

**Context.** HotSpot's Zero only interprets. Loops ran some hundred times slower than on a desktop JVM, and `javac` took 11 seconds for one line. HotSpot's own compilers make machine code, which a browser does not let anyone run; but a program may make a WebAssembly module and call it, as URE's libffi already does.

**Decision.** URE adds a compiler to Zero (`sdk/java/wasmJit_zero.cpp`). A method that was called, or went round its loops, 1,500 times is translated from bytecode to a module of one function, which goes into the program's function table (`ffi_code` in `crates/runtime/src/ffi.js`). The browser's own compilers do the optimizing.

- Compiled code works on the interpreter's frame. Locals are always written to it as well, and before anything that may collect garbage, throw or switch threads, so is the expression stack. The collector, stack traces and exceptions need to know nothing new.
- It can leave at any bytecode: the frame is complete, and the interpreter goes on there. So everything rare is the interpreter's: throwing and catching, null pointers, bad indexes, what is not resolved yet, `return` with locks held, safepoints. A method that left often at something unresolved is compiled again, five times at most.
- Loops are entered in the middle (on-stack replacement): code is made for the loop's start as well as for the method's.
- Compiled methods call each other directly. The one called makes its frame itself.
- The browser gives each thread about 984 KB of stack that nobody can measure, and running out ends the program. What runs Java counts what it uses, and `StackOverflowError` comes at 760 KB, however large the stack that a program asked for. Before, `-Xss8m` could end the JVM.
- Bytecode becomes WebAssembly's structured control flow by its dominator tree (Ramsey, "Beyond Relooper", 2022). Methods with loops that have two entrances, `jsr`, more than 8,000 bytes or very deep nesting stay interpreted.
- Classes from the JDK's own image are not verified at every start, like those of the boot loader.

**What proves it.** `tests/fixtures/java/Hot.java` uses every kind of bytecode, exceptions, locks, threads, collection and deep recursion. Its output has to equal that of an ordinary JVM (`tests/fixtures/java/Hot.txt`), also with `-XX:WasmJitThreshold=1`, which compiles each method at its first call.

**Price.** Code of our own inside HotSpot, about 1,000 lines, to keep up with new versions. A debugger that asks for events turns it off. `-XX:-UseWasmJit` does so by hand, `-XX:+TraceWasmJit` shows what is compiled.
