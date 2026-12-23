# ADR 0043: WebAssembly modules that a program loads while it runs

Status: accepted, 2026-12-22.

**Problem.** Node programs use WebAssembly themselves: `fetch` parses HTTP with it, and many npm packages carry a module so that they need no native code. Node for URE had no `WebAssembly`. The browser has it, but in the program's worker, where the program's JavaScript engine, itself WebAssembly, cannot reach the module's memory: `memory.buffer` would have to be an `ArrayBuffer` over memory that is not the program's.

**Options.** Interpreting modules inside the program (slow, as everything would be interpreted), copying memory back and forth at each call (wrong as soon as both sides keep a view), or one memory for both.

**Decision.** One memory for both. `crates/embed` rewrites a module before it is compiled:

- Its memory is a part of the program's, at a base that the module keeps in a variable of its own. Each access adds the base and is checked against the size, and traps as the browser's own check would. `memory.buffer` is an ordinary buffer over that part. When memory grows it may move; every module that uses it is told, and the old buffer is detached, as the standard has it.
- Functions are called through ones that take arguments from the program's memory and put results there. Calls of imports go to the program the same way, from WebAssembly to WebAssembly with no JavaScript between, so what is called may wait (JSPI).
- Threads share a memory by sending it to each other; each has its own `WebAssembly.Memory` on the one region. The program's memory is not a shared one for the browser, so `memory.atomic.wait32`, `wait64` and `notify` become calls of the program, which keeps one list of who waits: `Atomics.wait`, `Atomics.waitAsync` and WebAssembly wake each other. Ending a thread or interrupting it wakes it, too.
- `crates/runtime/src/embed.js` compiles and links with the browser's own `WebAssembly`, and keeps tables, globals, tags and exceptions, which the program knows by number. A call into a module runs on a browser stack of its own, as in ADR 0040, because traps can only be caught in JavaScript. Modules that import no functions, share no table and never grow their memory skip that.
- `sdk/node/v8/wasm.js` and `wasm.cc` are the JavaScript interface, made when a program first asks for `WebAssembly`.

The rewriter is part of Node, not of the page, so nothing else gets larger or slower. It checks each module first and refuses what it cannot rewrite.

**Limits.** `Suspending` and `promising` (JSPI), `toResizableBuffer`, `toFixedLengthBuffer` and `import source` are missing. 64-bit memories, several memories and garbage-collected types are not supported. A shared memory can grow only as far as there is room behind it. An instance whose functions can get into a table that others see stays until the program ends. A function that comes back out of a table another module filled with an imported one is equal in what it does, but not the same object. Native addons (`dlopen` of `.node` files) are not part of this.

**Tested.** `crates/embed/tests/embed.rs` runs modules as they are and rewritten, and compares results, memory and traps. `tests/fixtures/node/webassembly.cjs` and `threads.cjs` (shared memory, and waiting on it) print the same in URE as with Node on Linux, in both builds. Of the web platform's tests that Node carries, run once in URE's single-threaded build: `wasm/webapi` passes all 394; `wasm/jsapi` passes 1,858 and fails 233, most of them for what is missing above (Node on Linux passes 2,104). A call from JavaScript into a module and back takes about 1.6 µs; code inside a module runs as fast as in the browser.
