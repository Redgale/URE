# ADR 0040: Deep recursion on several browser stacks

Status: accepted, 2026-12-22.

**Problem.** A browser gives WebAssembly a stack of about 1 MB, whatever a program sets aside for its own. A program cannot see how much of it is left, and going past it ends the program. In Node for URE, about 1,250 nested calls of JavaScript were possible, and endless recursion ended Node instead of raising `RangeError`.

**Decision.** A program that recurses deeply can go on on another browser stack. `__ure_on_new_stack(f, arg)` in URE's C library (`sdk/musl/src/ure/stack.c`) asks the runtime (`linux.deeper`), which calls `f` through `WebAssembly.promising` from a suspending import: the browser suspends the first stack until `f` returns, and gives `f` one of its own. The program's own stack, in its memory, simply goes on.

- **Node's engine uses it** (`sdk/node/quickjs.patch`): after 250,000 bytes of its own stack it goes on on a new one. Functions of the engine that recurse in C (JSON, the parser, copying values) use more of the browser's stack than of their own, so each level counts 2,000 bytes more. The limit for all is 7 of the program's 8 MB, and beyond it the engine raises its usual `RangeError`.
- **It is not possible** without JSPI, or in a signal handler that the browser cannot suspend. The function says so and the engine raises the `RangeError` there.

**Measured** in Chrome 159: one stack holds 13,464 calls of a small C function. With 199 stacks, 400,000 nested calls took 9 ms.

**Tested.** `tests/browser/node.test.mjs`, in both builds: 9,000 nested calls, endless recursion, callbacks, getters, generators, `async` functions, JSON, source text and a worker thread print the same as in Node on Linux.

**Limits.** Regular expressions are parsed on one stack, so extremely nested ones are an error. Other programs do not use it yet: `js` (ADR 0011), Java and compiled C programs have one browser stack.
