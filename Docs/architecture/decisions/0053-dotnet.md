# ADR 0053: .NET with Mono's interpreter

Status: accepted, 2026-12-24

## Context

.NET runs in browsers already, as Blazor: one page, no processes, no sockets, no terminal, and an SDK that runs elsewhere. In URE programs in C#, F# and Visual Basic should be written, compiled, tested and run as on Linux, and find what Linux gives them.

.NET has two runtimes. CoreCLR compiles to machine code as it runs, which a browser does not allow a program to do for its own memory. Mono has an interpreter, and it is what Microsoft uses for WebAssembly, also in .NET 11.

## Decision

.NET 10.0.16 with `sdk/dotnet/ure.patch`, and the SDK 10.0.405, as the package `dotnet`.

- **The host is Linux.** Mono and the native libraries are compiled as for `linux` on the architecture `wasm`, against URE's musl (ADR 0032). The runtime identifier is `linux-wasm`; it imports `linux` and `unix-wasm`, so libraries choose their code for Linux.
- **One program.** There are no shared libraries. `dotnet` contains Microsoft's own host (`hostfxr`, `hostpolicy`), Mono, and the native parts of the libraries, with OpenSSL, zlib-ng, Brotli and ICU. `DllImport` finds these through the table that .NET has for single-file programs, and `DllImport("libc")` finds URE's C library.
- **Calls between managed and native code** need a function of the exact type in WebAssembly. `calls.py` writes one for each signature that .NET's own libraries use and for the usual ones besides, in both directions. Signatures that are nowhere among them fail with a message.
- **The libraries are Microsoft's**, from the SDK for `linux-x64`: they are portable code. Beside it they contain machine code, which Mono would ignore; `portable.cs` leaves that out, and the package becomes half as large. Only `System.Private.CoreLib` is compiled for this target.
- **Garbage collection is cooperative** (`GC_SUSPEND=coop`): threads stop at points where they can. The collector cannot see the locals of WebAssembly, but the interpreter keeps the values of managed code on a stack of its own in memory, which is searched. A test that allocates much passes with a collection before every single allocation.
- **Threads take turns** in the build without shared memory. The interpreter looks at the clock every 2,000 backward jumps, and lets the others go on after 10 ms.
- **`./app`**, which `dotnet build` puts beside `app.dll`, is a small program that finds .NET and lets `dotnet` take its place.
- **ICU 79.1** has 33 MB of data in one file. Mapping a file reads all of it here, so `sdk/icu/ure.patch` reads each item when it is first wanted. "Hello" starts in 0.15 s instead of 0.4 s.
- **`dotnet test`**: Microsoft's test platform stops at an architecture that it has no name for. It alone is told `X64` instead of `Wasm`; it compares and prints this.

## Consequences

- What is interpreted is slow: computing takes many times as long as with CoreCLR. `dotnet build` of a small program takes about 6 s after the first time, when the compiler's server runs, and 3 s with `DOTNET_CLI_USE_MSBUILD_SERVER=1`.
- Packages from NuGet with native libraries for other processors do not work.
- Programs that are made for one processor (`-r linux-x64`, native AOT, ReadyToRun) can be compiled but not run.
- `RuntimeInformation.ProcessArchitecture` is `Wasm`, and integers of the processor (`nint`) have 32 bits.

## Rejected

- Microsoft's build for browsers: it has no processes, and sockets, files and threads only as far as a page has them.
- CoreCLR: its interpreter was not complete in .NET 10, and it is not what Microsoft ships for WebAssembly.
- Compiling the libraries ahead of time (`mono-aot-cross`): larger downloads, and nothing for what users compile in URE. It remains possible for CoreLib and the compiler.
