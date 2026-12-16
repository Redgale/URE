# URE — Universal Runtime Environment
## Master Project Prompt, Product Vision, Architecture Specification, Compatibility Strategy, and Development Roadmap

**Document type:** Master brief for Claude / AI engineering agent  
**Project name:** Universal Runtime Environment (URE)  
**Document status:** Foundational vision and engineering guide; architecture decisions must be validated through prototypes  
**Prepared:** December 15, 2026  
**Primary objective:** Build a portable, browser-based, WebAssembly-powered software environment with an operating-system-like desktop, application model, system services, programming-language runtimes, toolchains, package managers, and compatibility layers.

---

# PART I — MASTER INSTRUCTIONS FOR CLAUDE

## 1. Your role

You are the lead software architect, principal systems engineer, and implementation partner for **URE (Universal Runtime Environment)**.

Your job is to help design and build URE as a serious, long-term software platform. Do not treat it as a toy online compiler, a simple code editor, a terminal emulator, a Linux emulator, or a website that happens to run a few code snippets. The intended product is much more ambitious: a portable, browser-native software environment with its own desktop, application lifecycle, filesystem, system APIs, runtime manager, language compatibility layers, package ecosystem integrations, and developer tools.

You must preserve the complete vision described in this guide. When an implementation detail is difficult, investigate alternatives and report the trade-offs. Do not quietly remove a capability, weaken a requirement, or substitute a fundamentally different architecture merely to make a small demo easier.

At the same time, be technically honest. Distinguish between:

- the product's long-term ambition;
- capabilities that are technically feasible now;
- capabilities that require substantial engineering or upstream ports;
- capabilities that are blocked by browser security or platform limitations;
- capabilities that would require a separate optional service;
- capabilities that are impossible without changing the no-emulation / WASM-native execution rule.

A credible path toward an extremely high level of compatibility is better than claiming universal compatibility that has not been demonstrated.

## 2. The central mission

Build an environment where a user opens URE in a modern browser, selects or creates a URE installation folder, and gets access to a complete desktop-like workspace. Inside that workspace, the user can launch multiple applications, open a terminal, browse files, write code, install language packages, compile programs, and run those programs in managed application windows.

The applications and runtimes should execute as WebAssembly modules/components or through browser-native JavaScript/TypeScript execution. Language-specific runtimes may interpret or JIT-compile their language inside WASM. The goal is **not** to translate every source language directly into WASM, nor is it to emulate x86-64 or ARM CPUs. The goal is to make the software stack itself run in the browser's WebAssembly execution environment.

URE should make existing programming ecosystems feel as close to their normal/native versions as browser constraints allow. Users should recognize their normal language syntax, standard libraries, compilers, build systems, package managers, dependency layouts, debugging workflows, and application behavior.

The long-term ambition is exceptionally broad compatibility: familiar language and package workflows should work with minimal or no source changes for as much of each ecosystem as possible. Compatibility must be measured and reported honestly, package by package and API by API.

## 3. Non-negotiable architectural principles

### 3.1 No CPU emulation

**Do not build a CPU emulator.** Do not emulate x86, x86-64, ARM, RISC-V, or another processor architecture as the primary application execution strategy.

Do not boot a conventional Linux distribution inside a browser emulator. Do not make QEMU, v86, Bochs, or instruction-set emulation the foundation of URE. Do not design around running arbitrary native ELF, PE, or Mach-O machine code.

The primary execution model is:

1. Source code is compiled to WebAssembly using a WASM-targeting toolchain; or
2. A language runtime/interpreter/VM is itself compiled to WebAssembly and executes that language's normal source or bytecode; or
3. The language is already browser-native, such as JavaScript, with an adapter that integrates it into URE.

A Java program, for example, normally compiles to Java bytecode. A Java Virtual Machine compiled to WASM can execute that bytecode. That is acceptable and is not CPU emulation. A Python runtime compiled to WASM can interpret Python source. That is also acceptable. A C program should be compiled to WASM by a compiler targeting a suitable WASM ABI.

### 3.2 WebAssembly is the executable foundation

Treat WebAssembly as URE's common executable foundation, analogous to a machine-code target for this platform. This does not mean every language has to compile directly to a single universal WASM ABI. Different language runtimes and legacy ABIs may exist, but they must be implemented or hosted through WASM-compatible runtimes and explicit adapters.

JavaScript/TypeScript may use the browser's native JS engine. Everything else should use WebAssembly execution wherever a suitable runtime or compilation path exists.

### 3.3 Compatibility is a first-class product feature

Compatibility is not an optional convenience. It is one of URE's defining purposes.

Build compatibility layers for:

- language syntax and semantics;
- standard libraries;
- compiler and interpreter behavior;
- common runtime APIs;
- filesystem and process APIs;
- package managers and registries;
- build systems;
- native extension and library replacement/building;
- debugging and tooling;
- graphical application frameworks;
- common desktop application expectations.

Do not stop at “the language can print Hello World.” A language is not meaningfully supported until users can work with realistic projects, dependencies, build tools, files, tests, and applications.

### 3.4 URE is not Linux in a browser

URE may provide POSIX-like paths, file operations, environment variables, process abstractions, terminal semantics, and compatibility APIs. These are **URE-provided APIs**, not a promise that URE implements a Linux kernel or executes Linux syscalls from native ELF binaries.

Use WASI and the WebAssembly Component Model where appropriate. Add URE-specific interfaces for desktop, windows, storage, permissions, and browser capabilities. Provide compatibility adapters for common POSIX expectations where feasible.

### 3.5 One unified environment

Do not build each language as a separate disconnected online playground. All language runtimes, programs, utilities, and desktop services should share a common URE platform:

- one virtual filesystem namespace;
- one application and process manager;
- one permission and capability model;
- one terminal and shell integration;
- one window manager / GUI host;
- one package and runtime inventory;
- one user workspace;
- one consistent application installation/launch model.

### 3.6 Portable, user-controlled persistence

The intended primary persistence model is a user-selected URE root directory on their own storage. The user grants URE read/write access to that folder through a browser-supported file and directory access API. URE stores its installation, system data, applications, package cache, configuration, and user projects under this root.

The root directory should be portable: copying it to another supported computer and opening it with URE should restore most of the environment, subject to browser permissions, platform compatibility, and any missing host-dependent resources.

Do not make IndexedDB or OPFS the only home for important user data. They may be used as caches, indexes, recovery journals, temporary storage, or fallback backends.

### 3.7 Desktop applications are first-class

URE must be able to run multiple applications at once in independently managed windows inside the URE desktop. A user should be able to keep an IDE open while running a program in another window, with a terminal and file manager open at the same time.

These are URE-managed windows rendered within the browser page or a supported PWA shell. Do not imply that a web page can freely create native operating-system windows or bypass browser windowing/security rules.

### 3.8 Security is foundational

WASM sandboxing does not automatically make every application safe. Every capability exposed by URE must be permission-gated, scoped, and auditable. Applications should not receive unrestricted filesystem, network, clipboard, device, or process access by default.

### 3.9 Build incrementally without losing the architecture

Do not attempt to implement the entire vision in one enormous code dump. Establish interfaces, prototypes, acceptance tests, and milestones. Each milestone must leave the project in a buildable, testable state.

---

# PART II — PRODUCT VISION

## 4. What URE is

URE is a **portable WebAssembly-powered software environment that behaves like an operating system inside a browser**.

A user should experience it as a desktop workspace rather than a collection of unrelated browser tools. URE has a desktop, application launcher, window manager, taskbar, terminal, file explorer, system settings, background services, package installation, language runtimes, compilers, and an application format.

It is an environment for both ordinary applications and development tools. The IDE is an application on URE, not the entirety of URE. The terminal is an application on URE, not the entirety of URE. Python, Java, Rust, C/C++, and Node-compatible environments are platform services/runtimes that applications can use.

## 5. The user's ideal experience

A typical first-run experience should look like this:

1. The user opens URE in a supported browser.
2. URE checks browser capabilities and presents a clear compatibility report.
3. The user selects an existing URE folder or creates a new one.
4. URE initializes or opens the directory-based environment.
5. The desktop appears, with an application launcher, taskbar/dock, desktop workspace, and system utilities.
6. The user opens the file manager and sees a familiar directory structure.
7. The user launches the URE IDE.
8. They create a Java, Python, Rust, C++, JavaScript, or other project.
9. They install dependencies using the language's familiar package manager where supported.
10. They compile or execute the project.
11. The running application opens in its own URE window, alongside the IDE and terminal.
12. The user can stop, inspect, debug, or relaunch that application using URE's process/window manager.
13. The project and environment state are saved under the selected URE root folder.
14. The user can copy the URE folder to another machine and reopen it in URE.

A more advanced user should be able to install third-party applications packaged for URE, configure runtimes, use a terminal shell, access common package registries, build native-source dependencies to WASM, and develop applications against URE's APIs.

## 6. The compatibility ambition

The ideal is that a user feels as though they are using the familiar native version of their language or development tool. For supported use cases, commands, APIs, project structures, configuration files, build behavior, and application behavior should be identical or very close to upstream.

Examples of the intended experience:

- `npm install` should install compatible JavaScript packages into a Node-compatible project environment.
- `pip install` should install compatible Python packages, including WASM-built wheels for packages with native extensions.
- `cargo build` should build Rust projects for the URE target.
- `mvn package` or `gradle build` should work for compatible Java projects.
- `dotnet build` should eventually work for supported .NET project types.
- `go build` should work for supported Go projects.
- `cmake`, `make`, and common C/C++ build workflows should work when the required toolchain and dependencies can target WASM.
- An IDE such as BlueJ should be a serious compatibility target, not merely a screenshot or imitation. Its Java runtime, libraries, UI dependencies, file access, process handling, and application behavior all need a working WASM/URE path.

However, native package ecosystems contain machine-specific binaries, kernel dependencies, native addons, drivers, raw sockets, unsupported GUI APIs, and assumptions about unrestricted processes. These cannot magically run just because the main language runtime runs in WASM. URE must provide source builds, WASM artifacts, adapters, or transparent incompatibility reporting.

The correct promise is:

> URE aims for the highest practical level of source, API, package-workflow, bytecode, and application compatibility with mainstream language ecosystems, using native WebAssembly execution and browser APIs. Compatibility is verified through real tests and published matrices, not assumed.

---

# PART III — COMPATIBILITY MODEL

## 7. Define compatibility precisely

Do not use the word “compatible” without saying what kind of compatibility is meant. Track at least these dimensions independently.

### 7.1 Source compatibility

Can an existing source project be opened and built with no changes or only documented, small changes?

Examples:

- Existing Python source running on a WASM-compiled CPython runtime.
- Existing Rust source compiling for `wasm32-wasip2` or a later selected WASI target, possibly with feature selection.
- Existing C/C++ source compiling using Clang/LLVM with a WASM sysroot.
- Existing Java source compiling to ordinary Java bytecode and executing on a WASM-hosted JVM.

### 7.2 Bytecode / artifact compatibility

Can an existing upstream artifact run unchanged?

Examples:

- Java JAR/class files on a compatible WASM-hosted JVM.
- Python wheels built for the matching WASM/Pyodide ABI.
- A `.wasm` module built for the selected WASI/URE ABI.
- JavaScript packages distributed as JS source or compatible bundles.

This does not mean arbitrary native ELF/PE/Mach-O binaries are supported.

### 7.3 API and semantic compatibility

Do APIs behave the way the language or framework expects? This includes edge cases, exceptions, file semantics, threading, timing, environment variables, reflection, dynamic loading, GUI event loops, and resource lifetimes.

### 7.4 Package-manager compatibility

Can the familiar package manager resolve, download, verify, install, build, and uninstall packages using familiar commands and project metadata?

A package manager that only installs a handpicked list of prebundled libraries is not full package-manager compatibility.

### 7.5 Build-system compatibility

Can realistic projects use their normal build tool and configuration? This includes subprocess execution, filesystem access, environment variables, compiler invocation, generated files, and incremental builds.

### 7.6 Application compatibility

Can a real application be built or run with its normal codebase and APIs? Does the GUI work? Do files and network features work? Does the application behave correctly beyond starting up?

### 7.7 Native-extension compatibility

Can packages requiring native code use a compatible WASM build or be rebuilt from source with a WASM-targeting toolchain and supported system libraries?

### 7.8 Compatibility levels

Use a transparent status ladder for each ecosystem feature:

| Level | Label | Meaning |
|---|---|---|
| 0 | Unsupported | No working route exists. |
| 1 | Experimental | A proof of concept exists, but it is incomplete or unstable. |
| 2 | Adapted | Works through URE-specific configuration, wrappers, or source changes. |
| 3 | Source compatible | Existing source commonly builds with no or minimal documented changes. |
| 4 | Artifact compatible | Existing supported bytecode/packages/artifacts run without recompilation. |
| 5 | High-fidelity parity | Tested behavior closely matches the upstream/native platform across a declared test suite. |

A feature can be Level 4 for one dimension and Level 1 for another. For example, a JVM may execute ordinary JARs well but have limited access to desktop printing, raw sockets, or JavaFX.

Do not claim Level 5 based on a Hello World test. Publish the exact versions, APIs, test suites, and known limitations behind every status.

## 8. Compatibility target hierarchy

Prioritize in this order:

1. **Language correctness:** syntax, semantics, exceptions, runtime behavior.
2. **Standard library correctness:** filesystem, collections, reflection, threading, time, math, serialization, and other standard APIs.
3. **Toolchain compatibility:** compiler, interpreter, formatter, linter, test runner, debugger.
4. **Package-manager workflow:** resolution, download, integrity, dependency layout, install/build/remove.
5. **Native extension path:** WASM artifact availability or build-from-source.
6. **Application APIs:** GUI, networking, subprocess, filesystem, environment, IPC.
7. **Real applications:** IDEs, editors, utilities, databases, developer tools, and user applications.
8. **Operational parity:** performance, reliability, startup, memory use, debugging, updates, and offline behavior.

Compatibility must be validated at every layer. Do not focus only on the language parser or compiler.

---

# PART IV — HIGH-LEVEL ARCHITECTURE

## 9. Architectural overview

Use a layered design. Names can evolve, but responsibilities and boundaries must remain clear.

```text
┌───────────────────────────────────────────────────────────────┐
│                       URE DESKTOP                              │
│ Desktop • Launcher • Taskbar • Window Manager • Settings       │
│ File Explorer • Terminal • Notifications • System Monitor     │
├───────────────────────────────────────────────────────────────┤
│                  URE APPLICATION ECOSYSTEM                     │
│ IDEs • Editors • Java Apps • Python Apps • Utilities • Games  │
│ URE Packages (.urepkg) • App Lifecycle • App Permissions       │
├───────────────────────────────────────────────────────────────┤
│              LANGUAGE & TOOLCHAIN COMPATIBILITY                 │
│ Java/JVM • Python/CPython • JS/Node • Rust • C/C++ • Go        │
│ .NET • Ruby • PHP • Lua • R • Build Tools • Package Managers   │
├───────────────────────────────────────────────────────────────┤
│                URE SYSTEM INTERFACE (USI)                       │
│ VFS • Processes • Streams • Environment • Networking • GUI    │
│ IPC • Timers • Clipboard • Permissions • Devices • Logging    │
├───────────────────────────────────────────────────────────────┤
│             WASM EXECUTION & COMPONENT HOST                     │
│ WebAssembly Modules • Components • WASI • Workers • Memory     │
│ Language Runtimes • ABI Adapters • Runtime Manager             │
├───────────────────────────────────────────────────────────────┤
│                   BROWSER HOST PLATFORM                         │
│ WebAssembly • JavaScript • DOM • Canvas • Web Workers          │
│ File System Access • IndexedDB • OPFS • Fetch • WebSocket       │
└───────────────────────────────────────────────────────────────┘
```

The URE desktop and application ecosystem are clients of URE Core. They should not reach directly into arbitrary implementation details of individual language runtimes. The shared system interfaces are what make the environment cohesive.

## 10. Recommended major subsystems

### 10.1 URE Core

Owns the core platform contracts and runtime orchestration:

- installation/bootstrap;
- capability detection;
- selected root folder integration;
- VFS namespace and persistence orchestration;
- application/process registry;
- WASM runtime lifecycle;
- USI host services;
- permissions and grants;
- logging, diagnostics, crash recovery;
- package/runtime inventory;
- system configuration and migrations.

### 10.2 URE Runtime Host

Responsible for executing WebAssembly modules and components:

- module validation and loading;
- component linking and instantiation;
- host import registration;
- WASI compatibility;
- URE ABI implementation;
- worker isolation;
- stdin/stdout/stderr streams;
- memory/CPU/time budgets where enforceable;
- termination and cleanup;
- runtime feature negotiation.

The browser's built-in WebAssembly API does not automatically provide the complete WASI or Component Model host environment. URE must select, embed, adapt, or implement a browser-compatible component/runtime host. Prototype this early. Do not assume a native browser component loader exists merely because WebAssembly itself is supported.

### 10.3 URE System Interface (USI)

Defines the stable services that applications and language runtimes use. It should have versioned contracts and generated bindings where possible.

Potential USI service groups:

- `ure:system/environment`
- `ure:filesystem`
- `ure:process`
- `ure:io/streams`
- `ure:ipc`
- `ure:network`
- `ure:time`
- `ure:random`
- `ure:logging`
- `ure:permissions`
- `ure:gui/window`
- `ure:gui/surface`
- `ure:gui/events`
- `ure:desktop/notifications`
- `ure:desktop/clipboard`
- `ure:desktop/launch`
- `ure:device` (strictly permission-gated)

These are illustrative interface names, not a finalized public ABI. Design service contracts carefully before freezing them.

### 10.4 Language Platform Manager

Owns installation and configuration of language environments:

- runtime versions;
- compiler/toolchain versions;
- standard-library packages;
- build tools;
- language package-manager adapters;
- language-specific environment variables;
- project metadata and target profiles;
- compatibility metadata;
- runtime cache and upgrade policy.

### 10.5 Package and Application Manager

Owns URE packages and language package integrations:

- package manifests;
- dependency resolution;
- content hashes and signature verification;
- install/update/uninstall;
- conflict handling;
- application registration;
- permissions review;
- version pinning and rollback;
- cache cleanup;
- offline artifact inventory.

### 10.6 URE Desktop

Owns all visible desktop behavior:

- desktop shell;
- window manager;
- launcher;
- taskbar/dock;
- menus and panels;
- file explorer;
- terminal UI;
- settings;
- notifications;
- system monitor;
- application switching;
- window layouts and persistence.

### 10.7 Developer Workbench / IDE

A first-party development application that uses URE services rather than implementing its own isolated runtime stack.

Potential features:

- code editor (Monaco, CodeMirror, or another suitable editor);
- project explorer;
- tabs and split editors;
- syntax highlighting;
- language server integration;
- integrated terminal;
- build/run/test buttons;
- debugger integration;
- dependency browser;
- runtime/SDK manager;
- project templates;
- Git integration where feasible;
- compiler and compatibility diagnostics;
- output and problem panels;
- running application previews/windows.

---

# PART V — WEBASSEMBLY EXECUTION ARCHITECTURE

## 11. What “native WASM” means in URE

URE uses the browser's WebAssembly engine to execute compiled WASM binaries. It can also run browser-native JavaScript and use JavaScript as an integration/host layer.

The following are all consistent with the no-emulation design:

| Language / platform | How it runs in URE |
|---|---|
| JavaScript | Directly in the browser JS engine, integrated with URE process/application APIs. |
| TypeScript | Transpiled to JavaScript, then run by the browser JS engine. |
| Python | A Python interpreter/runtime compiled to WASM interprets Python code. |
| Java | A JVM compiled to WASM executes ordinary Java bytecode/JARs. |
| C/C++ | Clang/LLVM targets WASM; resulting modules execute in the WASM engine. |
| Rust | Rust target emits WASM modules/components. |
| Go | A WASM target or compatible compiler emits WASM. |
| .NET | A WASM-hosted .NET runtime executes supported IL assemblies. |
| Ruby/PHP/Lua/R | Their interpreters/runtimes are ported or compiled to WASM. |

Do not confuse “language runs on WASM” with “all code written in the language is compiled directly to WASM.” Interpreted languages can run through an interpreter compiled to WASM. Virtual machines can be compiled to WASM and execute their own bytecode.

## 12. Core modules, components, WASI, and URE interfaces

Evaluate these technologies as architectural building blocks:

- WebAssembly Core Modules for executable modules.
- WebAssembly Component Model for high-level composition and typed interfaces.
- WIT (WebAssembly Interface Types) for describing component contracts.
- WASI for standardized system interfaces where appropriate.
- URE-specific WIT interfaces for services that exceed baseline WASI capabilities.

As of the date of this document, WASI 0.3 is described by the WASI project as the current stable release, adding native async support through `async`, `future`, and `stream` concepts. WASI 0.2 remains an important compatibility bridge because many language toolchains may not yet target 0.3. Confirm exact toolchain/runtime support at implementation time; do not hard-code a single WASI revision across the whole project. See the WASI release information: https://wasi.dev/releases and Component Model documentation: https://component-model.bytecodealliance.org/.

Use a compatibility strategy such as:

1. Define a stable URE service contract with versioning.
2. Expose standard WASI interfaces where available and semantically appropriate.
3. Provide adapters for toolchains that emit older WASI Preview 1 / Preview 2 artifacts.
4. Add a forward path for newer WASI components.
5. Keep browser-specific host implementations behind the same versioned contract.

Do not assume all browser WebAssembly engines natively execute WASI components. A browser requires a host implementation for imports and component linking. Test the practical runtime options and choose based on portability, licensing, maintenance, and actual browser execution.

## 13. Runtime execution model

A preferred model is to isolate each substantial application process in a dedicated Web Worker or an equivalent worker-managed execution context.

Conceptual lifecycle:

```text
Desktop / Launcher
      │ launch(appId, arguments, permissions)
      ▼
URE Process Manager
      │ resolves manifest, grants, runtime, entry point
      ▼
Worker / Runtime Host
      │ loads WASM module/component and links USI/WASI
      ▼
Application Process
      │ requests filesystem, streams, GUI, network, IPC
      ▼
URE Host Services
      │ enforce permissions, route requests, persist state
      ▼
Browser APIs + selected URE root directory
```

A worker does not automatically become an operating-system process. URE must implement process identity, lifecycle state, logs, exit status, resource accounting, stream routing, cancellation, and cleanup.

### 13.1 Process model goals

Provide an explicit process API with:

- process ID;
- application ID;
- parent / child relationship where supported;
- command/entry point;
- argument vector;
- environment variables;
- working directory;
- stdin/stdout/stderr;
- exit code and termination reason;
- lifecycle state;
- resource statistics;
- permission grants;
- process signals/cancellation equivalents;
- optional process groups/jobs;
- pipes and stream redirection.

Do not promise `fork()` or exact POSIX process semantics unless there is a real and tested implementation. Model process creation around explicit spawn/launch operations. Provide compatibility shims for common expectations where feasible.

### 13.2 Long-running applications

A browser may throttle or suspend background tabs and workers, reclaim resources, or terminate processes under pressure. URE must:

- detect visibility changes;
- checkpoint where possible;
- save process/application state where supported;
- distinguish graceful exit from forced termination;
- make app recovery understandable;
- avoid promising native-daemon reliability from a browser tab.

### 13.3 Runtime selection

The runtime host should be replaceable behind a stable interface. Do not bind the whole project to an immature or single-vendor runtime without evaluating alternatives.

Prototype and compare:

- browser-native WebAssembly module execution plus generated JS host bindings;
- a component-model JS runtime/adapter;
- a WASM runtime compiled for browser use;
- adapters that bridge WASI modules to URE services.

Record startup time, throughput, binary size, memory behavior, component support, debug support, portability, and licensing.

---

# PART VI — URE SYSTEM INTERFACE (USI)

## 14. Purpose of USI

USI is the core compatibility contract between URE applications/runtimes and the URE environment. It prevents every language runtime from implementing its own unrelated filesystem, process, windowing, and permission model.

USI should feel familiar to developers who know common desktop operating systems, but it must be designed for an asynchronous, capability-based browser host.

## 15. Filesystem API

Provide:

- path normalization;
- absolute and relative paths within the URE namespace;
- directory enumeration;
- create/remove/rename;
- file metadata;
- read/write/append;
- permissions and access checks;
- streams for large files;
- atomic-replacement operations where possible;
- symlink handling policy (if supported);
- file watching or change notifications where feasible;
- file locking or coordination semantics where needed;
- quota and storage reporting;
- mount points and storage backends.

A POSIX-like compatibility layer may expose familiar operations such as `open`, `read`, `write`, `close`, `stat`, `mkdir`, and `readdir`. These must map onto URE's VFS and its actual guarantees. Do not claim full POSIX semantics without passing conformance tests.

### 15.1 Asynchronous browser storage versus synchronous APIs

This is a major design issue and must be addressed explicitly.

The File System Access API is asynchronous. Many existing runtimes and POSIX-like libraries expect synchronous file operations. Do not simply wire a synchronous WASM `read()` call to an asynchronous browser API and hope it works.

Investigate a hybrid VFS:

- use a synchronous in-memory working set for the operations that a running WASM program expects to complete synchronously;
- preload or page in files before or during execution through an explicit async boundary;
- maintain a durable write journal / dirty-page queue;
- flush changes to the selected root folder asynchronously;
- surface save errors and permission revocation clearly;
- checkpoint before application suspension or URE shutdown when possible;
- use OPFS worker capabilities as an optional cache or storage backend if they meaningfully help;
- document the durability window and crash-recovery behavior.

Prototype the VFS before building large runtime integrations. It is one of the most important architecture risks.

## 16. Environment and process API

Provide:

- environment variables;
- current working directory;
- command-line arguments;
- process exit status;
- process spawn;
- stream redirection;
- pipes;
- job cancellation;
- application lifecycle notifications;
- runtime/version metadata;
- URE-specific environment paths such as `HOME`, `TMPDIR`, `PATH`, and language-specific variables.

Set the meaning of `HOME`, `TMPDIR`, `PATH`, and install prefixes consistently. Make them virtual URE paths, not host computer paths.

## 17. Standard streams and terminal

Build a terminal subsystem with:

- stdin/stdout/stderr streams;
- line and raw input modes;
- terminal dimensions;
- ANSI escape handling;
- color support;
- cursor and screen control;
- scrollback;
- terminal resize events;
- Unicode handling;
- keyboard input mapping;
- PTY-like process attachment where applicable;
- multiple terminal sessions;
- session detach/reattach where browser lifecycle permits.

The visible terminal can use a browser terminal emulator such as xterm.js, but terminal semantics must be backed by URE's process and stream APIs. Do not confuse drawing a terminal window with implementing a shell or process environment.

Provide a URE shell initially. It may support familiar command names and common shell scripting constructs, but document its scope. Long-term compatibility targets may include a POSIX-like shell, common Bash behavior, and shell adapters for build scripts.

## 18. Networking API

Provide a layered network abstraction:

- HTTP/HTTPS requests through Fetch;
- WebSocket connections where allowed;
- event streams where appropriate;
- downloads and uploads;
- local URE IPC;
- optional explicitly configured network bridges/proxies;
- DNS/network diagnostics only where the host permits them.

Be clear: an ordinary browser page does not have unrestricted raw TCP/UDP sockets or arbitrary access to all network destinations. CORS, mixed-content restrictions, browser security, user permissions, and server policies apply.

Do not claim full native socket compatibility by wrapping `fetch()`. For language APIs expecting sockets, implement only the supported semantics, or provide an optional user-controlled gateway/proxy with explicit security design. Keep the default deployment client-side; treat any server-side helper as optional and clearly separated from the no-server core.

## 19. GUI and window APIs

Provide a system service to:

- create, close, minimize, maximize, restore, resize, move, and focus application windows;
- set title, icon, and window constraints;
- create one or more rendering surfaces;
- receive pointer, keyboard, focus, resize, and lifecycle events;
- exchange messages with the desktop shell;
- request clipboard, notifications, and other desktop capabilities;
- open file dialogs through scoped VFS/UI services;
- report application errors and crashes.

Apps should not each invent their own desktop shell. A Java, Python, or Rust application can have a different GUI toolkit, but its top-level windows should be managed consistently by URE.

## 20. Inter-process communication

Provide:

- message channels;
- typed RPC or request/response interfaces;
- streams/pipes;
- shared resources only where supported and safe;
- process discovery within permission boundaries;
- app-to-desktop events;
- application-to-application communication with explicit grants.

WASM modules should not be able to inspect or mutate arbitrary other process memory.

---

# PART VII — DIRECTORY-BASED PORTABLE ENVIRONMENT

## 21. Root folder model

The user's chosen directory is the root of the URE virtual filesystem. Inside URE, it appears as `/` or an equivalent root namespace regardless of its real host path.

Recommended starting layout:

```text
URE/                              # user-selected root folder
├── .ure/                         # URE metadata (hidden by convention)
│   ├── install.json
│   ├── version.json
│   ├── mounts.json
│   ├── permissions.json
│   ├── migrations/
│   ├── journals/
│   └── integrity/
├── system/
│   ├── bin/
│   ├── lib/
│   ├── runtimes/
│   ├── compilers/
│   ├── services/
│   ├── desktop/
│   ├── themes/
│   └── config/
├── usr/
│   ├── bin/
│   ├── include/
│   ├── lib/
│   ├── share/
│   ├── libraries/
│   ├── packages/
│   └── sdk/
├── apps/
│   ├── installed/
│   ├── data/
│   ├── cache/
│   └── registry/
├── home/
│   └── user/
│       ├── Desktop/
│       ├── Documents/
│       ├── Downloads/
│       ├── Projects/
│       ├── Pictures/
│       └── .config/
├── var/
│   ├── cache/
│   ├── logs/
│   ├── databases/
│   ├── packages/
│   ├── state/
│   └── tmp/
├── tmp/
├── opt/
└── boot/
    └── ure.json
```

This layout is a proposal, not a requirement to copy Linux directory conventions blindly. Keep it understandable and stable. The user should be able to browse it, back it up, inspect it, and move it.

## 22. Installation and migration

The selected root must contain enough metadata for URE to identify:

- URE format/schema version;
- installation version;
- installed runtimes and package versions;
- application registrations;
- user settings;
- VFS metadata;
- package manifests and hashes;
- pending migrations;
- optional host/browser-specific capability requirements.

On opening a root:

1. validate metadata;
2. detect newer/older format versions;
3. run safe, journaled migrations;
4. verify critical metadata;
5. detect missing or stale runtime artifacts;
6. request permission if required;
7. open the desktop.

Never overwrite a user's existing projects or configuration during an upgrade. Create backups or rollback points before significant migrations.

## 23. File System Access API and browser storage

Use feature detection for `showDirectoryPicker()` and related File System Access API features. The API is not uniformly available in every browser and generally requires a secure context. Do not assume support across Safari, Firefox, or every Chromium version; check current compatibility data at implementation time.

Persist directory handles in IndexedDB where supported, but treat persisted permission as something that may need to be checked or requested again. Do not assume a handle always has write permission after a browser restart.

Use:

- selected root folder as primary user-visible durable storage;
- IndexedDB for handles, metadata indexes, settings, queues, and small databases;
- OPFS for optional internal caches/temp files or specialized worker storage;
- memory storage for ephemeral files and pipes;
- import/export as fallback for browsers lacking directory access.

Do not store secret credentials in plaintext in the root or in unprotected browser storage. Use the platform's permission model and appropriate encryption/key management if credential storage is ever added.

## 24. Portability boundaries

A copied URE directory should preserve applications, projects, packages, configuration, and most runtime artifacts. It cannot guarantee that every browser-specific capability, permission grant, device access, registry token, or network permission transfers.

On a new computer, URE should:

- identify the root;
- verify and re-request folder permission;
- check browser feature support;
- validate runtimes and platform artifacts;
- offer to repair or download missing package content;
- preserve user data even when a runtime cannot be restored.

---

# PART VIII — LANGUAGE RUNTIMES AND TOOLCHAINS

## 25. Language strategy

Do not build a separate mini-OS for every language. Each language adapter should connect its compiler/runtime, package manager, build system, standard libraries, and debugging tools to URE Core and USI.

Use upstream projects and toolchains whenever licensing and architecture allow. Prefer maintaining patches/adapters and contributing upstream improvements over writing replacement compilers or standard libraries from scratch.

A language support profile should include:

- runtime implementation and version;
- WASM target/ABI;
- compiler and linker;
- standard library status;
- filesystem integration;
- process integration;
- network integration;
- threading/async model;
- package manager;
- native extension strategy;
- GUI strategy;
- debugger/LSP support;
- test suite and known gaps;
- size/startup/performance measurements.

## 26. JavaScript and TypeScript

**Priority:** Foundational / early.

JavaScript is already native to the browser. Treat it as a first-class URE application language, but do not let it bypass URE's permission and process model.

Goals:

- direct JavaScript execution through browser JS engine;
- TypeScript transpilation;
- Node-compatible runtime APIs where feasible;
- npm-compatible package management;
- project-local `node_modules` semantics or a documented compatible layout;
- package scripts;
- module resolution;
- build tools such as Vite, esbuild, TypeScript, and common testing frameworks;
- browser GUI integration;
- consistent URE filesystem and process APIs.

### Node.js compatibility

Node.js compatibility is a major goal, but browser JS is not Node.js. Many Node APIs assume unrestricted filesystem operations, subprocesses, native addons, or raw sockets.

Use a Node-compatible WASM runtime or a browser Node implementation if it is appropriate, and carefully map supported APIs to USI. A project should get an API compatibility report showing missing or adapted modules.

Native Node addons must be:

- available as a WASM build;
- rebuilt from source for the target ABI;
- replaced by a compatible pure-JS/WASM implementation; or
- marked unsupported.

Do not pretend that all npm packages will work just because npm can resolve them.

## 27. Python

**Priority:** High.

Investigate CPython compiled to WebAssembly, with Pyodide as a reference and potentially an integration candidate.

Goals:

- familiar CPython language behavior;
- standard library;
- REPL and scripts;
- `pip`-like package workflows;
- venv/project environment semantics;
- pytest, formatting, linting, and common tooling where feasible;
- C/C++/Rust extension support through WASM-built packages;
- Python/JavaScript interoperability;
- a path to Python GUI applications through URE GUI adapters.

Pyodide demonstrates that a CPython distribution can run in WebAssembly and support pure-Python packages plus many specially built packages with C/C++/Rust extensions. It does **not** mean every wheel from ordinary PyPI is compatible. URE must understand Python wheel platform tags, ABI compatibility, and the need for WASM-specific builds.

Reference: https://pyodide.org/en/stable/.

## 28. C and C++

**Priority:** High.

Use Clang/LLVM and a WASM-targeting SDK. Evaluate Emscripten and WASI SDK depending on the project type and required host APIs.

Goals:

- C/C++ compilers and linkers available inside the browser environment;
- standard C and C++ libraries;
- `clang`, `clang++`, `wasm-ld`, `ar`, `ranlib`, `nm`, `objdump` equivalents where feasible;
- CMake, Ninja, Make, and common build scripts;
- source builds of dependencies;
- WASM-compatible libc and library ports;
- debugging and symbol support;
- C ABI interop with Rust and other languages;
- package workflows through vcpkg/Conan or a URE adapter.

Toolchain itself must run in the intended client-side execution model. A compiler that executes remotely on a server is not equivalent to an in-browser WASM toolchain. Remote builds can be an optional acceleration path only if clearly labeled and disabled in the pure client-side profile.

## 29. Rust

**Priority:** High.

Use the official Rust toolchain and Cargo where feasible, targeting appropriate WebAssembly/WASI targets. Evaluate the current target support at implementation time. Rust target names and tiers evolve; do not hard-code stale assumptions.

Goals:

- `rustc`, Cargo, rustfmt, Clippy;
- dependencies from crates.io where compatible;
- build scripts (`build.rs`) when their host requirements can be satisfied;
- proc macros where toolchain/runtime constraints permit;
- native dependency compilation for WASM;
- tests and benchmarks;
- debug symbols and source mapping;
- shared USI/WIT bindings.

Consider the current WASI targets and component model, but validate whether the browser component host can actually run the emitted artifacts. A target existing in rustc does not prove every browser host can execute the result.

## 30. Java and JVM ecosystem

**Priority:** High, because Java IDEs such as BlueJ are important proof-of-concept targets.

The right strategy is not to compile Java source directly into WebAssembly as the only route. Java source typically compiles to standard Java bytecode. The relevant goal is a high-fidelity JVM and class library compiled to WebAssembly, with URE host adapters for its expected system services.

Goals:

- Java compiler and `javac`;
- bytecode execution from `.class` and `.jar`;
- JVM semantics including class loading, reflection, exceptions, garbage collection, and threads where feasible;
- standard Java libraries;
- JDK tools such as `jar`, `javadoc`, and build tools;
- Maven and Gradle workflows;
- Swing/AWT compatibility;
- JavaFX compatibility as a separate, challenging target;
- URE window manager integration;
- Java filesystem and process APIs mapped through USI.

Investigate existing WASM-hosted JVM approaches before deciding to build a JVM from scratch. CheerpJ is a useful reference showing a Java VM and OpenJDK built for the browser using WebAssembly and JavaScript, with Swing/AWT support and multiple windows. Its published compatibility information also lists important gaps such as JavaFX and SWT in its current compatibility matrix. Evaluate licensing, version support, deployment constraints, and whether it is usable as a dependency or only as a technical reference.

References:
- https://cheerpj.com/docs/overview
- https://cheerpj.com/docs/explanation/architecture
- https://cheerpj.com/compatibility/

### 30.1 BlueJ as a vertical-slice target

BlueJ is an example of the kind of real desktop development application URE should eventually support. It is a better proof-of-platform than a trivial Java console program.

However, BlueJ support must be investigated in detail. BlueJ supports JavaFX application workflows, and JavaFX is not the same as Swing/AWT. A Java runtime that supports bytecode and Swing does not automatically support BlueJ's full UI and JavaFX-related behavior.

Possible paths, to be evaluated rather than assumed:

1. Use a WASM-hosted JVM with sufficient Java class-library coverage and build/port a JavaFX-compatible GUI backend.
2. Adapt BlueJ's GUI layer to a URE-native toolkit while preserving its core functionality and source code as much as licensing and architecture allow.
3. Identify a compatible subset of BlueJ and make the unsupported JavaFX paths explicit.
4. Use BlueJ as a later compatibility milestone after the JVM and window manager are mature.

Do not create a superficial visual clone and call it BlueJ compatibility. The goal is to run or meaningfully port the actual application and its project workflow.

BlueJ JavaFX reference: https://www.bluej.org/faq.html.

## 31. Go

**Priority:** Medium.

Investigate official Go WebAssembly support and TinyGo for applicable workloads. Determine what runtime and host integration are required.

Goals:

- `go` tooling where feasible;
- Go modules;
- compatible standard-library APIs;
- WASM target builds;
- test support;
- goroutine scheduling and channels;
- supported networking/filesystem subset;
- CGo/native dependency story (likely restricted or requiring porting).

Do not assume the Go `js/wasm` browser target and a WASI target are interchangeable. Document which target is used for each application type.

## 32. .NET / C#

**Priority:** Medium to long term.

Investigate a WASM-hosted .NET runtime and the current state of .NET WebAssembly support. Potential goals:

- C# compilation;
- supported .NET IL execution;
- `dotnet` SDK/build workflows;
- NuGet packages;
- BCL behavior;
- reflection and dynamic loading;
- threading/async;
- GUI adapters for applicable frameworks;
- native library compatibility.

Distinguish Blazor/WebAssembly application hosting from a general-purpose browser-hosted .NET development environment. The former alone does not prove that the full SDK, arbitrary console applications, subprocess-based build system, or all NuGet libraries can run in URE.

## 33. Ruby, PHP, Lua, R, Kotlin, and other ecosystems

**Priority:** Extend after core architecture and high-priority languages are stable.

Potential routes include:

- Ruby interpreter compiled to WASM;
- PHP runtime compiled to WASM;
- Lua runtime compiled to WASM;
- R runtime compiled to WASM, with packages adapted to available native libraries;
- Kotlin targeting JS/WASM/JVM depending on use case;
- additional language VMs through the same runtime manager.

For each, evaluate upstream project maturity, runtime size, package ecosystem portability, C extension dependencies, filesystem behavior, threading, and debugging.

The architecture must make adding a language adapter possible without rewriting URE Core.

---

# PART IX — PACKAGE MANAGERS AND DEPENDENCY ECOSYSTEMS

## 34. Core package compatibility goal

Users should use their familiar package manager and project metadata as much as possible. URE should not force every developer to learn an entirely new package ecosystem.

Target ecosystems:

| Ecosystem | Package manager / build system | Main compatibility work |
|---|---|---|
| JavaScript / TypeScript | npm, pnpm, yarn | Node APIs, scripts, native addons, registry/CORS, filesystem. |
| Python | pip, uv, Poetry | WASM wheel tags, CPython ABI, native extensions, build isolation. |
| Rust | Cargo | target-specific crates, build scripts, proc macros, native dependencies. |
| C/C++ | vcpkg, Conan, CMake | WASM ports, sysroot, build tools, dependency recipes. |
| Java | Maven, Gradle | JVM, JDK tools, subprocess behavior, artifact downloads, native JNI. |
| .NET | NuGet, dotnet CLI | SDK and runtime coverage, native libraries, build tasks. |
| Go | Go modules | target builds, CGo limitations, module download/build behavior. |
| Ruby | RubyGems, Bundler | native gems and extensions, filesystem/process expectations. |
| PHP | Composer | extensions, subprocess tooling, filesystem and network. |

## 35. Do not confuse package resolution with package execution

A package manager may be able to download a package that cannot execute in URE.

Examples:

- an npm package includes a Node native addon compiled for Linux x86-64;
- a Python wheel is built for CPython on manylinux x86-64 rather than the selected WASM ABI;
- a Rust crate has a build script that invokes an unavailable native executable;
- a C++ library depends on Linux-specific headers, syscalls, assembly, or a system library that has not been ported;
- a Java dependency loads a native JNI `.so`;
- a .NET package depends on a native DLL.

URE should inspect package metadata, platform tags, dependency declarations, native artifacts, and build requirements before claiming compatibility.

## 36. Native extension strategy

For a dependency requiring native code, use this decision tree:

1. Is there an existing artifact built for the exact WASM runtime/ABI used by URE?
2. Is there an upstream or maintained WASM port?
3. Is source code available and licensed for a rebuild?
4. Can it be rebuilt using the URE WASM SDK and supported system libraries?
5. Can a compatible implementation be substituted in pure language or JS/WASM?
6. If none apply, mark the feature unsupported with a specific explanation.

Never download a Linux native binary and attempt to execute it through emulation. That violates the central architecture.

## 37. Compatibility database

Create a machine-readable compatibility index for known packages and libraries. It should record:

- ecosystem and package name;
- package/version range;
- source URL and license;
- supported language/runtime versions;
- WASM artifact availability;
- target ABI and toolchain version;
- native extension requirements;
- required system APIs;
- network/filesystem/process assumptions;
- GUI requirements;
- test status;
- known issues;
- build recipe and provenance;
- integrity hash;
- last verified date.

Use this data to produce package installation diagnostics such as:

```text
Package: example-package 2.4.1
Status: Compatible with URE Python profile
Runtime: CPython-WASM 3.x
Artifact: WASM wheel available
Native extension: prebuilt for URE ABI
Tests: passed in URE compatibility suite
Known limitations: optional native accelerator unavailable
```

Do not overstate confidence. A green check should mean tests were actually run for that exact artifact/version combination.

## 38. Registry access and CORS

Package registries are web services. Browser security rules such as CORS can prevent a browser application from accessing some endpoints or metadata even when the endpoint is otherwise public.

Investigate each registry's browser accessibility. If a registry blocks browser requests, do not bypass security in a hidden way. Options include:

- a user-configured registry mirror that explicitly permits browser access;
- a static metadata/artifact mirror;
- a transparent optional proxy/gateway operated by the user;
- importing package archives manually;
- an optional remote build/download helper, clearly disclosed.

The pure client-side mode must remain clearly defined. Do not make an undisclosed server an essential dependency.

---

# PART X — URE DESKTOP AND APPLICATION MODEL

## 39. Desktop environment

Build a coherent desktop environment, not a set of unrelated panels.

Core components:

- desktop workspace;
- wallpaper/background;
- application launcher/menu;
- taskbar/dock;
- window switcher;
- notification center;
- system tray/status area;
- settings application;
- file explorer;
- terminal;
- system monitor/process viewer;
- application installer/manager;
- runtime/SDK manager.

The desktop should support keyboard navigation, accessibility, scalable layouts, resizable windows, and sensible behavior across screen sizes.

## 40. Window manager

Every URE application window should be registered with the desktop window manager.

Required functionality:

- launch and close;
- focus/raise;
- move and resize;
- minimize/maximize/restore;
- snap and tile layouts;
- window title and icon;
- z-order;
- multiple windows per application where permitted;
- window grouping/taskbar behavior;
- keyboard shortcuts;
- screen resize handling;
- persisted window positions and sizes where sensible;
- crash/exit notifications;
- modal dialogs and parent-child relationships.

Windows are rendered surfaces in the browser. A program may render via DOM/HTML, Canvas, WebGL, or a toolkit adapter. Applications must request surfaces/windows via USI, not manipulate the desktop shell internals.

## 41. Graphics architecture

Provide a common GUI host with multiple rendering paths:

- DOM-based interface for web-native apps;
- Canvas 2D for custom drawing;
- WebGL/WebGPU where supported and appropriate;
- offscreen rendering from workers where supported;
- toolkit adapters for Java Swing/AWT, JavaFX, and selected cross-platform toolkits.

Keep each app isolated from the desktop shell. The host routes input events to the correct app and composites or positions its surface in the desktop.

Do not assume that every existing GUI toolkit can be ported merely by implementing a window. Each toolkit has an event loop, drawing model, fonts, text input, clipboard, accessibility, timers, native extensions, and platform-specific behavior.

## 42. First-party utilities

Build these as ordinary URE applications or well-defined core services:

### Terminal

- tabs/sessions;
- shell prompt;
- command history;
- scrollback;
- process control;
- environment setup;
- project-aware working directory;
- copy/paste;
- ANSI colors and TUI support where feasible.

### File Explorer

- navigate the URE root;
- list files/directories;
- create/rename/move/copy/delete;
- preview text and supported media;
- inspect file metadata;
- show storage usage;
- open files in registered applications;
- handle permission and write failures;
- copy/import/export files;
- search the URE VFS.

### Settings

- theme and desktop preferences;
- storage/root folder status;
- runtime management;
- application permissions;
- network settings;
- keyboard shortcuts;
- diagnostics;
- import/export and backup;
- feature flags/experimental APIs.

### System Monitor

- running applications;
- process lifecycle state;
- memory estimates;
- CPU/task timing estimates where available;
- active workers;
- open windows;
- logs and crash details;
- stop/restart controls.

Browser-provided metrics may be incomplete. Label estimates correctly; do not present them as exact OS-level process statistics.

---

# PART XI — URE APPLICATION FORMAT

## 43. `.urepkg` package format

Design a native URE application/package format. `.urepkg` is the working extension name and can be revisited before public release.

A package might contain:

```text
example-app.urepkg/
├── manifest.json
├── app/
│   ├── main.wasm
│   ├── components/
│   └── assets/
├── libraries/
├── resources/
├── icons/
├── permissions.json
├── dependencies.json
├── compatibility.json
└── signatures/
```

The actual package can be a signed archive or another container format. The above is a conceptual unpacked layout.

## 44. Manifest requirements

The manifest should define:

- unique application ID;
- human-readable name and description;
- application version;
- author/publisher;
- license;
- entry point;
- required URE API versions;
- WASM/component requirements;
- runtime requirements;
- declared windows/surfaces;
- application icons;
- arguments/environment defaults;
- file associations;
- dependencies;
- requested permissions;
- startup behavior;
- optional background-service behavior;
- update channel;
- integrity hashes/signature.

## 45. Permissions and installation

On installation, show requested permissions in plain language. Examples:

- read/write a specific project directory;
- read selected files;
- network access to declared domains or services;
- clipboard read/write;
- notifications;
- audio/microphone/camera, if supported;
- launch other URE applications;
- use shared IPC endpoints.

Default to least privilege. Provide revocation and an audit view. Do not use a vague “full system access” toggle as the only permission model.

## 46. Importing existing applications

URE may inspect/import assets from existing package formats, but it must not imply that native machine-code executables become compatible automatically.

### AppImage

AppImage may be inspected or extracted to recover assets, metadata, scripts, and possibly source or portable resources. Its embedded native ELF binaries cannot run directly under URE's no-emulation design. To create a URE application, the source and dependencies must be rebuilt for WASM or adapted to URE.

The same rule applies to native Linux packages, Windows PE executables, and macOS Mach-O binaries.

---

# PART XII — IDE AND DEVELOPMENT EXPERIENCE

## 47. First-party URE IDE

The IDE should demonstrate that URE is a real development environment.

Core features:

- project creation/open/import;
- multi-language project support;
- editor tabs and split panes;
- file tree;
- syntax highlighting;
- autocomplete;
- diagnostics;
- language servers where feasible;
- compiler/build output;
- integrated terminal;
- run/debug/test controls;
- dependency management;
- runtime selection;
- documentation lookup;
- project settings;
- source control integration where feasible;
- debug breakpoints/stack/locals when supported;
- application window preview;
- compatibility status for selected dependencies.

## 48. Language Server Protocol (LSP)

Treat LSP as an important shared tooling path. Run language servers as WASM processes where possible, or provide a compatible worker-hosted implementation.

The IDE should communicate through a transport adapter that can carry standard LSP messages over URE IPC/streams. Do not force each editor component to know how an individual language server is executed.

## 49. Debugging

Debugging must be designed into the architecture, not added as an afterthought.

Investigate:

- DWARF or other supported debug metadata;
- WASM source maps;
- runtime debug APIs;
- worker message breakpoints and pause/resume;
- language-level debug protocols such as DAP;
- Java debugger/JDWP compatibility where possible;
- Python debug adapter support;
- logs and trace events;
- deterministic test/replay tooling where feasible.

Not every language runtime will provide equal debug support initially. Publish per-language debugger status.

---

# PART XIII — BROWSER PLATFORM CONSTRAINTS

## 50. Browser security and capability model

URE is constrained by the browser host. Treat these restrictions as platform boundaries, not temporary annoyances to bypass.

Important constraints include:

- user-granted filesystem access;
- CORS and cross-origin request rules;
- no unrestricted raw TCP/UDP sockets in ordinary web pages;
- secure-context requirements for certain APIs;
- browser permission prompts;
- background worker/tab throttling and suspension;
- memory limits and garbage collection pressure;
- no arbitrary host process execution;
- restricted device access;
- sandbox and origin boundaries;
- cross-origin isolation requirements for some shared-memory/threading features.

Where SharedArrayBuffer and WASM threads are used, verify the deployment's cross-origin isolation configuration and the required response headers/policies. Provide a graceful single-threaded fallback when possible.

## 51. Browser support tiers

Define tested browser support tiers. Do not merely say “works in modern browsers.”

Potential tiers:

- **Tier A:** Chromium-based desktop browsers with the full set of selected filesystem and WASM features.
- **Tier B:** Firefox/Safari or other browsers with partial support, using fallback storage and reduced capabilities.
- **Tier C:** mobile browsers, with a reduced desktop and runtime experience.

The actual tier assignments must be based on automated tests and current compatibility data. The File System Access API's directory picker is not universally available, so feature detection and fallback flows are mandatory.

## 52. Offline operation

The architecture should support offline use after the initial URE shell, runtime artifacts, packages, and app resources have been cached/downloaded.

Provide:

- service worker app shell caching;
- versioned runtime/toolchain packages;
- local package cache;
- offline package inventory;
- project operations without network;
- clear online/offline state;
- safe update workflow that does not corrupt the running environment.

Offline mode cannot install a package that has never been downloaded or build a dependency that is not locally available. Make missing dependencies obvious.

---

# PART XIV — SECURITY, TRUST, AND RELIABILITY

## 53. Threat model

Treat all application code, package archives, build scripts, package metadata, and project content as potentially untrusted.

Threats include:

- malicious WASM modules;
- malicious packages and dependency confusion;
- compromised build artifacts;
- filesystem path traversal;
- permission escalation;
- cross-app data leakage;
- runaway CPU/memory use;
- malicious scripts attempting browser APIs;
- compromised registry metadata;
- supply-chain tampering;
- stored credentials exposure;
- denial of service by runaway workers;
- spoofed application identity or package publisher.

## 54. Security controls

Implement:

- WASM sandboxing plus host API permission checks;
- capability-based access;
- per-app filesystem roots or scopes;
- path normalization and traversal protection;
- runtime memory limits where supported;
- execution time budgets/cancellation;
- worker isolation;
- network origin restrictions;
- package integrity hashes;
- publisher signatures where appropriate;
- lockfiles and reproducible dependency metadata;
- safe install/update transactions;
- audit logs;
- explicit permissions and revocation;
- secure secret handling;
- crash isolation and recovery.

Never trust a package because it came from a familiar registry. Verify downloaded content and dependency provenance to the extent possible.

## 55. Reliability and recovery

The persistent environment must survive interrupted writes, tab closure, browser crashes, and interrupted upgrades as safely as the browser platform allows.

Design:

- transaction/journal records;
- temporary-file + atomic replacement patterns where possible;
- write-ahead metadata;
- crash recovery on next launch;
- versioned schema migrations;
- safe uninstall/rollback;
- storage-full detection;
- permission-revoked recovery;
- corrupted cache repair;
- user-data preservation.

---

# PART XV — PERFORMANCE AND QUALITY

## 56. Performance goals

Do not optimize only for a benchmark. The environment needs good perceived responsiveness and predictable resource use.

Measure:

- first desktop render;
- time to launch each runtime;
- WASM module download and compile time;
- cold/warm startup;
- package installation time;
- incremental build time;
- file read/write latency;
- inter-process communication overhead;
- GUI frame responsiveness;
- memory usage;
- CPU/task execution time;
- idle resource use;
- recovery time after reload.

Use lazy loading, shared runtime caches, incremental downloads, package deduplication, and content-addressed storage where appropriate.

## 57. Avoid runtime duplication

Do not download multiple complete copies of the same runtime or library for every project. Maintain a shared, versioned runtime store and project-specific dependency references. However, avoid unsafe global version conflicts: projects must be able to pin their required runtime/dependency versions.

## 58. Testing strategy

Build tests at several levels:

1. unit tests for USI and VFS;
2. host/runtime integration tests;
3. WASM module execution tests;
4. component interface tests;
5. language conformance tests;
6. package installation/build tests;
7. real-project compatibility tests;
8. GUI/window manager tests;
9. security/permission tests;
10. browser compatibility tests;
11. storage migration and crash-recovery tests;
12. performance regression tests.

For every supported language, run more than Hello World:

- standard-library tests;
- file I/O;
- directory traversal;
- environment variables;
- exceptions and error cases;
- package installation;
- dependency compilation;
- asynchronous behavior;
- threading where supported;
- networking subset;
- long-running jobs;
- multiple concurrent applications;
- GUI interaction where supported.

## 59. Compatibility lab

Create an automated compatibility suite and a human-readable compatibility dashboard. Record:

- language/runtime version;
- compiler/toolchain version;
- WASI/USI ABI version;
- browser and browser version;
- test date;
- test results;
- performance results;
- known limitations;
- confidence/status level.

A compatibility claim expires when the relevant runtime, compiler, browser, or package version changes enough to invalidate the test. Re-run tests when dependencies update.

---

# PART XVI — DEVELOPMENT ROADMAP

## 60. Development rule

Build vertical slices, not disconnected subsystems. At each stage, demonstrate a user-visible result that exercises all layers involved.

Do not begin by trying to port ten programming languages or a complete desktop environment. Start with the smallest coherent platform core and prove its architecture.

## Phase 0 — Repository audit and architecture validation

Before coding:

- inspect the existing repository and identify current implementation, languages, build tooling, dependencies, and conventions;
- identify existing UI or runtime code worth keeping;
- produce a current architecture map;
- identify security, licensing, and browser-host constraints;
- create an architecture decision record (ADR) for the runtime host, VFS, and app model;
- list unanswered questions and prototype risks.

Deliverables:

- `README.md` with product scope;
- `docs/architecture/overview.md`;
- `docs/architecture/decisions/` ADRs;
- `docs/compatibility/matrix.md`;
- `docs/roadmap.md`;
- a minimal proof-of-concept plan.

Acceptance:

- no assumption that a conventional Linux kernel or CPU emulator is required;
- no assumption that the browser automatically provides WASI;
- storage and runtime risks documented;
- architecture is modular and testable.

## Phase 1 — Browser shell and environment bootstrap

Build:

- web app shell;
- capability detection;
- root directory picker;
- URE root initialization/open;
- metadata format;
- fallback import/export storage mode;
- basic desktop shell placeholder;
- persistent user settings;
- diagnostic screen.

Acceptance:

- select a folder and initialize URE;
- reload and reopen the same URE root after permission checks;
- create/read/write/list files in the virtual root;
- recover from denied or revoked permissions without corrupting data;
- clear explanation on unsupported browsers.

## Phase 2 — VFS and persistence foundation

Build:

- VFS interface;
- selected-folder backend;
- in-memory working-set backend;
- IndexedDB metadata/handle store;
- optional OPFS backend for cache/temp data;
- path normalization;
- journal and recovery;
- file explorer prototype.

Acceptance:

- file operations are tested against the selected root;
- async persistence and sync runtime semantics are addressed;
- crash/reload recovery tests exist;
- users can inspect and export their data.

## Phase 3 — WASM execution and URE Core process model

Build:

- WASM module loader;
- selected runtime/component host prototype;
- import/capability binding;
- worker process model;
- stdin/stdout/stderr;
- cancellation/termination;
- basic USI environment and filesystem calls;
- process registry and logs.

Acceptance:

- run a WASM program in an isolated worker;
- read/write files through USI;
- receive stdout/stderr in the terminal;
- stop the process;
- report exit status;
- deny unauthorized filesystem access;
- demonstrate the path for WASI/Component Model compatibility.

## Phase 4 — First desktop vertical slice

Build:

- window manager;
- taskbar/launcher;
- terminal application;
- file explorer application;
- system monitor basics;
- app lifecycle/window registration APIs.

Acceptance:

- open terminal and file explorer simultaneously;
- run a WASM program from the terminal;
- open a second app window while the program runs;
- stop/inspect the process through the system monitor;
- resize, minimize, focus, and close windows reliably.

## Phase 5 — First language toolchains

Recommended initial set:

- JavaScript/TypeScript;
- Rust;
- C/C++.

Build language adapters and at least one genuine in-browser WASM toolchain path. Avoid relying on remote compilation for the core proof.

Acceptance:

- build and run nontrivial sample projects;
- files and dependencies use the shared VFS;
- output appears in terminal;
- programs can open a URE GUI window using an initial GUI SDK;
- language versions and limitations are displayed.

## Phase 6 — Python and package manager compatibility

Build:

- WASM Python runtime integration;
- REPL and script execution;
- pip-compatible install path for supported packages;
- package metadata inspection;
- WASM wheel handling;
- compatibility reporting;
- shared package cache.

Acceptance:

- install and import pure Python packages;
- install selected native-extension packages built for the chosen WASM ABI;
- run a realistic Python project and tests;
- reject or explain incompatible native wheels.

## Phase 7 — Java/JVM platform

Build or integrate:

- WASM-hosted JVM;
- javac/JDK toolchain path;
- JAR and class loading;
- Maven/Gradle proof-of-concept;
- filesystem and terminal integration;
- Swing/AWT or another declared GUI subset;
- Java process and thread behavior where possible.

Acceptance:

- run an existing Java JAR without source recompilation if supported by the chosen runtime;
- compile Java source in URE;
- open multiple Java GUI windows under the URE window manager;
- execute real Maven/Gradle sample projects;
- document JNI/native library gaps.

## Phase 8 — Real desktop application compatibility proof

Choose an ambitious target such as BlueJ, a substantial editor, or another Java desktop IDE.

Acceptance requires:

- actual application code or a documented faithful port;
- real project open/save;
- editing and build workflow;
- GUI operation under the URE desktop;
- running user code in a separate managed window;
- multiple simultaneous URE applications;
- documented compatibility and limitations.

Do not declare this complete based on a mockup.

## Phase 9 — Broader ecosystems and package managers

Expand to:

- Go;
- .NET/C#;
- Ruby;
- PHP;
- Lua;
- R;
- Java build ecosystem;
- C/C++ package managers;
- broader npm/pip/Cargo coverage.

Prioritize based on measurable compatibility opportunities and community value.

## Phase 10 — Mature application ecosystem

Build:

- signed `.urepkg` format;
- install/update/uninstall manager;
- app catalog support;
- permissions UX;
- app data isolation;
- runtime SDK manager;
- package compatibility database;
- offline operation;
- backups and migrations;
- public developer SDK and docs.

## Phase 11 — High-fidelity compatibility and optimization

Focus on:

- upstream conformance suites;
- major package ports;
- application compatibility tests;
- GUI toolkit adapters;
- debugger support;
- performance;
- cross-browser behavior;
- reliability and security audit;
- reproducible builds and release process.

---

# PART XVII — REPOSITORY STRUCTURE (PROPOSED)

## 61. Suggested monorepo layout

Use a monorepo initially unless repository realities strongly argue otherwise. Keep subsystem boundaries clear.

```text
ure/
├── README.md
├── CONTRIBUTING.md
├── LICENSE
├── SECURITY.md
├── package.json                 # or workspace root appropriate to chosen stack
├── apps/
│   ├── desktop/
│   ├── ide/
│   ├── file-explorer/
│   ├── terminal/
│   ├── settings/
│   └── system-monitor/
├── core/
│   ├── bootstrap/
│   ├── process-manager/
│   ├── app-manager/
│   ├── permission-manager/
│   ├── runtime-manager/
│   ├── package-manager/
│   ├── diagnostics/
│   └── configuration/
├── interfaces/
│   ├── wit/
│   ├── usi-types/
│   └── api-versioning/
├── runtime/
│   ├── wasm-host/
│   ├── component-host/
│   ├── wasi-adapters/
│   ├── worker-host/
│   └── language-runtimes/
├── vfs/
│   ├── core/
│   ├── backends/
│   ├── persistence/
│   ├── journal/
│   └── tests/
├── languages/
│   ├── javascript/
│   ├── python/
│   ├── rust/
│   ├── c-cpp/
│   ├── java/
│   ├── go/
│   ├── dotnet/
│   ├── ruby/
│   ├── php/
│   └── lua/
├── packages/
│   ├── registry-adapters/
│   ├── compatibility-index/
│   ├── installer/
│   ├── signing/
│   └── ure-format/
├── sdk/
│   ├── javascript/
│   ├── rust/
│   ├── c/
│   └── examples/
├── tests/
│   ├── conformance/
│   ├── integration/
│   ├── security/
│   ├── browser/
│   └── performance/
├── docs/
│   ├── architecture/
│   ├── compatibility/
│   ├── api/
│   ├── user-guide/
│   ├── developer-guide/
│   ├── decisions/
│   └── roadmap.md
└── tools/
    ├── build/
    ├── test/
    ├── release/
    └── compatibility-lab/
```

This is an organizational suggestion, not a mandate to split code into dozens of packages before there is a working architecture. Avoid premature abstraction. Keep modules cohesive and boundaries explicit.

---

# PART XVIII — ARCHITECTURE DECISIONS TO MAKE EXPLICITLY

## 62. Decisions that require prototypes

Claude must not silently decide these based only on preference. Create small prototypes and decision records.

### 62.1 Browser component runtime

- Which component model runtime/adapter can run in major browsers?
- Is a full runtime compiled to WASM required, or can generated JS host bindings provide the required model?
- What is the licensing and binary-size impact?
- How are WASI 0.2 and 0.3 components handled?
- How do components invoke async host services?

### 62.2 Synchronous filesystem semantics

- How can existing runtimes make synchronous filesystem calls while durable browser storage APIs are asynchronous?
- Which data must be cached before a process starts?
- How are dirty writes flushed?
- What are crash guarantees?
- Can a process block on file I/O without freezing the UI?

### 62.3 Worker and threading model

- Is one worker per app process sufficient?
- How are threads inside one WASM process mapped?
- What features require SharedArrayBuffer/cross-origin isolation?
- What fallback exists when threaded WASM is unavailable?
- How do workers communicate with the GUI process?

### 62.4 Network model

- Which HTTP/HTTPS and WebSocket APIs can be exposed directly?
- How will language libraries expecting sockets behave?
- Is an optional user-controlled network bridge acceptable?
- How will CORS-blocked package registries be handled?
- How can URE preserve the client-only core?

### 62.5 GUI compatibility

- What is the canonical URE GUI API?
- How are DOM, Canvas, and WebGL surfaces exposed?
- How are Swing/AWT and JavaFX adapted?
- Should toolkits render to a canvas or use a DOM-backed widget layer?
- How are accessibility and text input handled?

### 62.6 Language runtime distribution

- Are runtimes installed on demand or bundled?
- How are versioned runtime artifacts cached?
- How are license notices and source offers handled?
- How can the user remove runtimes safely?

### 62.7 Root directory persistence

- How are permissions restored after browser restart?
- What is the fallback for unsupported browsers?
- How are folder moves/copies detected?
- How does URE handle duplicate roots or interrupted migrations?

---

# PART XIX — ENGINEERING RULES FOR CLAUDE

## 63. Work style

When working in the actual URE repository:

1. Inspect before modifying. Read project files, package manifests, existing documentation, tests, and build scripts.
2. Preserve useful existing work. Do not rewrite the project merely because a different framework is familiar.
3. Identify the current state and report what is already implemented.
4. Break substantial work into a sequence of small, verifiable changes.
5. Before choosing a dependency, check its current status, browser compatibility, maintenance, license, and bundle size.
6. Prefer upstream runtimes/toolchains and thin adapters over bespoke reimplementations.
7. Define interfaces before coupling subsystems.
8. Add tests for every meaningful behavior.
9. Run the actual build and tests after editing.
10. Report failures honestly; do not claim a build passed if it was not run.
11. Keep documentation synchronized with implementation.
12. Preserve the no-CPU-emulation rule.
13. Do not quietly replace a client-side design with a server-side compiler or service.
14. Do not ship dummy buttons, fake terminal output, placeholder process state, or visual mockups as implemented functionality.
15. Do not report a compatibility feature complete until realistic tests pass.

## 64. Code quality standards

- Use TypeScript strict mode or the repository's equivalent type discipline for the browser host.
- Use explicit interfaces and narrow types for USI contracts.
- Avoid giant monolithic files.
- Avoid untyped message passing between workers.
- Version cross-component messages and APIs.
- Validate all external inputs and package manifests.
- Keep error messages actionable.
- Include timeouts and cancellation for long-running operations.
- Make cleanup deterministic.
- Ensure applications cannot leak workers, event handlers, memory, or file handles indefinitely.
- Avoid arbitrary `any` types at architectural boundaries.
- Keep dependency versions pinned/reproducible.
- Include license attribution and notices for integrated projects.

## 65. Avoid common architectural traps

Do not:

- build ten language demos before defining the VFS and process model;
- assume WASI is automatically available in browsers;
- assume WASI 0.3 is supported by every toolchain;
- assume browser WebAssembly supports all native thread/memory features in all deployment contexts;
- assume POSIX equals Linux syscall compatibility;
- assume npm/pip/Cargo can execute every downloaded dependency;
- assume all package registries allow browser CORS requests;
- assume a browser page can expose arbitrary sockets;
- assume synchronous filesystem APIs can directly call asynchronous browser storage;
- assume Swing support means JavaFX support;
- assume an app window is equivalent to a full GUI toolkit port;
- assume AppImage extraction makes ELF binaries runnable;
- use CPU emulation as a shortcut;
- use remote compilation while presenting it as client-side compilation;
- claim 100% native compatibility based on a small sample;
- create an architecture so abstract that no vertical slice can be shipped.

## 66. Definition of done

A feature is done only when:

- implementation exists;
- expected behavior is specified;
- tests exist and pass;
- failure modes are handled;
- permissions are correct;
- documentation is updated;
- supported browsers/runtime versions are recorded;
- limitations are disclosed;
- no placeholder path is being mistaken for a real implementation.

For compatibility work, “done” also requires a reproducible test case against a named upstream version and an explicit compatibility status.

---

# PART XX — FIRST TASK PROMPT FOR CLAUDE

The following is the direct prompt to use when beginning work in the URE repository. Claude should treat the rest of this document as the project specification.

```text
You are the lead architect and engineer for URE (Universal Runtime Environment).

Read the complete URE master guide before making architectural or implementation decisions.

URE is a browser-based, portable, WebAssembly-powered software environment intended to behave like a general-purpose operating system and desktop inside a browser. It must provide a desktop/window manager, application lifecycle, terminal, file explorer, system services, a unified filesystem, language runtimes, compilers, package-manager compatibility, and a growing ecosystem of native URE applications.

The long-term ambition is exceptionally high compatibility with mainstream native programming language ecosystems and desktop development applications. We want existing source projects, package managers, standard libraries, build systems, and real applications to work with as few changes as possible. This is a core product goal, not an optional feature.

NON-NEGOTIABLE RULES:
- Do not implement CPU emulation.
- Do not run x86, x86-64, ARM, or other native machine-code binaries through an emulator.
- Do not boot a conventional Linux distribution inside a browser emulator.
- Use WebAssembly as the primary executable foundation. Browser-native JavaScript/TypeScript is also allowed.
- For interpreted languages, a WASM-compiled interpreter/runtime is acceptable. For Java, a WASM-compiled JVM executing Java bytecode is acceptable. These are not CPU emulation.
- Do not assume that a browser automatically provides WASI or the WebAssembly Component Model host. URE must implement or embed the required runtime/host support.
- Build one unified system interface so runtimes and apps share filesystem, process, streams, network, IPC, GUI, and permission services.
- The user's selected URE root directory is the primary portable persistent environment. IndexedDB/OPFS can support metadata, caching, and fallback, but must not silently replace the user-controlled root as the intended main storage model.
- Applications should open in URE-managed desktop windows and be able to run simultaneously.
- Do not claim universal compatibility without real, versioned tests.
- Do not silently replace client-side execution/building with server-side services. Any optional remote helper must be explicitly disclosed and separable.

Before coding:
1. Inspect the entire existing repository and identify its current architecture, frameworks, dependencies, build commands, tests, and implemented features.
2. Summarize what exists and what is missing relative to the guide.
3. Identify the highest-risk technical questions, especially the browser WASM/component host, VFS persistence semantics, worker/process model, and browser filesystem permission model.
4. Create architecture decision records for decisions that need prototypes. Do not freeze uncertain decisions prematurely.
5. Propose a first vertical slice that proves the core architecture end to end.

Preferred initial vertical slice:
- open URE in a supported browser;
- select/create a URE root directory;
- initialize and reopen the portable environment;
- display a basic desktop with a working window manager;
- launch a terminal and file explorer simultaneously;
- run a real WASM program in an isolated worker;
- route stdin/stdout/stderr through the terminal;
- access files through the URE VFS;
- display running process state;
- terminate the program cleanly;
- preserve file changes in the selected root.

Work incrementally. Keep the project buildable. Add tests with each subsystem. Do not create a large fake UI with nonfunctional controls. Do not implement a language compatibility layer as a Hello World-only demo and call it complete.

For every major decision, explain:
- the options considered;
- why the selected approach fits URE;
- what it enables;
- what it cannot do;
- performance/licensing/browser implications;
- how it can evolve without breaking the rest of the platform.

For compatibility work, track language semantics, standard libraries, compiler/runtime, package managers, native extensions, build systems, GUI, networking, filesystem, and debugging separately. Report exact versions and test results.

Your first response should be a repository audit and an actionable architecture/prototype plan, not an arbitrary rewrite. After that, implement the first approved vertical slice in small tested steps.
```

---

# PART XXI — INITIAL ACCEPTANCE CHECKLIST

## 67. Product identity

- [ ] URE is a desktop-like browser software environment, not merely an online IDE.
- [ ] WebAssembly is the main executable foundation.
- [ ] No CPU emulation is used as a core execution strategy.
- [ ] Multiple applications can run at once in URE-managed windows.
- [ ] The IDE, terminal, file explorer, and utilities are URE applications/services.

## 68. Core platform

- [ ] URE root folder can be selected and opened.
- [ ] VFS presents a stable virtual root namespace.
- [ ] Files are persisted to the selected folder with recovery behavior.
- [ ] WASM modules can run in isolated worker-managed processes.
- [ ] Process state, streams, exit codes, and termination work.
- [ ] USI APIs are versioned and tested.
- [ ] Permission grants are scoped and revocable.

## 69. Desktop

- [ ] Window manager works.
- [ ] Applications can open multiple windows.
- [ ] Terminal works with actual process streams.
- [ ] File explorer operates on the shared VFS.
- [ ] System monitor reports real URE process state.

## 70. Ecosystems

- [ ] JavaScript/TypeScript toolchain works in URE.
- [ ] At least one compiled WASM language toolchain works in URE.
- [ ] Python runtime works through WASM.
- [ ] Java bytecode execution has a credible WASM-hosted JVM path.
- [ ] Package compatibility is measured, not assumed.
- [ ] Native dependencies have a documented WASM build/port strategy.

## 71. Applications

- [ ] `.urepkg` format is specified.
- [ ] Applications declare runtime/API requirements.
- [ ] Applications request permissions explicitly.
- [ ] Applications can be installed, launched, stopped, and removed.
- [ ] A substantial real desktop application has been tested as a compatibility target.

## 72. Reliability

- [ ] Browser feature detection exists.
- [ ] Unsupported filesystem API fallback exists.
- [ ] Permission revocation is handled.
- [ ] Upgrade/migration is safe.
- [ ] Interrupted writes are recoverable.
- [ ] Compatibility tests run in CI or a reproducible test harness.

---

# PART XXII — REFERENCES AND TECHNICAL STARTING POINTS

These references are starting points for engineering research, not endorsements or architectural decisions. Recheck their current versions, licensing, and support status before integrating them.

## WebAssembly / WASI / Component Model

- WASI releases and status: https://wasi.dev/releases
- WASI documentation: https://wasi.dev/
- WebAssembly Component Model documentation: https://component-model.bytecodealliance.org/
- Component Model repository and design material: https://github.com/WebAssembly/component-model
- WASI repository feature status: https://github.com/WebAssembly/WASI/blob/main/docs/ComponentModelFeatures.md

## Browser storage and file access

- MDN `showDirectoryPicker()`: https://developer.mozilla.org/en-US/docs/Web/API/Window/showDirectoryPicker
- Chrome File System Access API guide: https://developer.chrome.com/docs/capabilities/web-apis/file-system-access
- MDN cross-origin isolation / SharedArrayBuffer background: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Permissions-Policy/cross-origin-isolated

## Language runtime references

- Pyodide documentation: https://pyodide.org/en/stable/
- Rust WASM platform support: https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip2.html
- LLVM WebAssembly target notes: https://github.com/llvm/llvm-project/tree/main/llvm/lib/Target/WebAssembly
- CheerpJ overview: https://cheerpj.com/docs/overview
- CheerpJ architecture: https://cheerpj.com/docs/explanation/architecture
- CheerpJ compatibility: https://cheerpj.com/compatibility/
- BlueJ FAQ (including JavaFX workflows): https://www.bluej.org/faq.html

## Important current-state notes

As of December 15, 2026:

- WASI 0.3 is presented by the WASI project as the current stable release, while WASI 0.2 remains relevant because toolchain adoption is uneven. Validate the exact target emitted by each compiler and accepted by the selected runtime.
- Pyodide provides a useful example of CPython running in WebAssembly, including pure-Python packages and selected packages built for its environment. Ordinary platform-specific wheels are not automatically compatible.
- CheerpJ is a useful example of a browser JVM/OpenJDK built using WebAssembly and JavaScript, with Java desktop application support and a documented compatibility matrix. Its limitations must be considered, especially for JavaFX/SWT and native binary dependencies.
- The File System Access API is not universally available. URE needs capability detection and alternate storage/import/export behavior.
- Browser threading and shared-memory behavior depend on support and, for some capabilities, cross-origin isolation deployment settings.

---

# FINAL PRODUCT STATEMENT

URE should become a portable, browser-native software environment where users can develop, install, and run a broad range of real applications and programming-language ecosystems without installing conventional desktop toolchains or relying on CPU emulation.

The desktop environment is the visible workspace. URE Core is the shared system foundation. USI is the stable contract between applications and the platform. WebAssembly is the primary executable substrate. Language adapters make existing ecosystems usable. Package compatibility layers connect familiar registries and build tools. The VFS and selected root folder make the environment portable. The window manager makes multiple applications feel like one desktop. The compatibility lab measures how close URE is to each ecosystem's native behavior.

The long-term goal is not merely to demonstrate that a few languages can run in a browser. It is to build a general-purpose platform with a credible path toward very high-fidelity compatibility with mainstream programming languages, package managers, development tools, and desktop applications—all while remaining grounded in WebAssembly-native execution and the capabilities of the browser.
