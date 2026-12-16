# ADR 0011: JavaScript and TypeScript programs run in QuickJS

Status: accepted, 2026-12-16.

**Problem.** The guide allows the browser's own JavaScript engine for JavaScript, as long as programs stay within URE's permission and process model, and asks for as much of Node's API as is feasible.

**Decision.** The package `js` runs programs in QuickJS-ng, compiled to WebAssembly, with a part of Node's API on top. TypeScript and JSX are translated by oxc. Modules are found as in Node (`node_modules`, `exports`, `package.json`, CommonJS and ES modules), and TypeScript files and extensions that are left out are found too.

**Why not the browser's engine**

- Node's API is full of functions that return their result at once, such as `readFileSync`, `require` and `execSync`. In the single-threaded build a program waits for the kernel by being suspended (JSPI). The browser suspends only WebAssembly, not JavaScript.
- A program would share a worker's global scope with URE, including IndexedDB, where the handle of the user's folder is kept. `confine` would then protect nothing, unless every such way out were found and closed, in every browser version.

**The price** is speed. Compared with Node 26 on the same machine: a loop over numbers is about 25 times slower, work in `Map` and `sort` 2 to 4 times. Programs for which that matters can be written in C or C++. Window programs in JavaScript may still use the browser's engine later, when there is an isolated place for them.

The API is in `crates/js/src/node`, written in JavaScript: it consists of the classes and functions that programs inherit from and call, and it runs inside the WebAssembly engine like them. Everything it needs from the system is in Rust.

**Evidence.** The programs in `tests/js` print the same in `js` and in Node 26, natively and in both builds. `process.platform` is `wasi`, and `process.versions.node` is missing, because this is not Node.

**Limits**

- Missing: network (`http`, `net`, `fetch`), `stream`, `zlib`, `worker_threads`, `crypto` except random values, `child_process.spawn` and `fork`, `Intl`, native addons, reading single keys. Using one gives an error that names it.
- `fs.promises` and `exec` do their work at once and only answer later, so nothing else runs meanwhile. The same is true while waiting for standard input.
- Types are not checked. There is no package manager for npm yet. Packages copied into `node_modules` work if they need nothing from the list above.
- About 1,250 nested calls are possible (Node: about 10,000), because a browser's stack is small. Going further is a `RangeError`. Data that is nested thousands of levels deep ends the program when it is parsed or written as JSON.
- A CommonJS module that an ES module imports runs earlier than in Node: before the ES modules that are imported above it.

**Alternatives.** Boa (pure Rust, slower and less complete), the browser's engine with all ways out removed (see above), a build of Node itself (no usable one exists for WebAssembly without its JIT and libuv).
