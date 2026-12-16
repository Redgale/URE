# ADR 0013: The interface stays in Rust, and builds lists as one piece of HTML

Status: accepted, 2026-12-16.

**Problem.** URE's logic and interface are Rust compiled to WebAssembly, on the assumption that this needs less memory and processor time than JavaScript. The user asked to check that, and to use whatever is most efficient.

**Measured** in Chrome 158 on this computer, median of 11 runs, same work in both languages:

| Work | Rust | JavaScript |
|---|---|---|
| Making and sorting 50,000 file names | 13 ms | 37 ms |
| A byte loop over 8 MB (checksum) | 71 ms | 125 ms |
| 5,000 file rows, one element at a time | 161 ms | 109 ms |
| The same with layout by the browser | 269 ms | 202 ms |
| 5,000 file rows as one HTML string | 29 ms, 120 ms with layout | not measured |

**Finding.** The assumption holds for logic, by a factor of two to three. It does not hold for page elements: a WebAssembly program reaches them only through JavaScript, so every step costs a little more. For a few elements that cannot be noticed. For long lists it can.

**Decision.** Rust stays: the kernel, the file system, the shell and the terminal are logic, and a second language for the interface would double the types and the tools for little gain. Anything that can have many elements is built as one HTML string with a single set of event listeners on its container, which avoids the crossings. Names are escaped in one place (`dom::escape`).

**Not measured.** Memory. Rust has no garbage collector and stores text in one byte per Latin character, but each WebAssembly memory only ever grows.
