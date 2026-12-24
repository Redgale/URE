# ADR 0056: Perl, PHP and Ruby compile and load extensions

Status: accepted, 2026-12-24. Builds on ADR 0055 (libraries of Linux programs) and 0047 (a true `fork`).

## Context

Much of CPAN, RubyGems and PECL has parts in C, compiled when it is installed. Perl, PHP and Ruby could not load any: they are prepared for `fork` by Asyncify, which does not know the functions of libraries, and a child would have lacked its parent's libraries.

## Decision

- **Children have their parent's libraries.** The image that starts a child carries them as bytes, with their places in memory and in the table (`dl.js` `keep`, `again`). They are compiled again in the child: on `file:` pages Chrome does not deliver compiled modules to other workers.
- **`fork` below a library's function** cannot copy the stack, as the library is not prepared. `dl.js` sees such functions in the browser's stack trace; `fork` then lets the child borrow the memory (ADR 0032), which serves every child that starts a program from the function that called `fork`. Perl's `system`, backticks and `open` do (`perl.rs` makes them call `fork` directly). A child that wants to go on in a callback of a library does not get far.
- **Ruby's garbage collector** looks for objects on the C stack. WebAssembly keeps variables elsewhere, where nobody can look. Ruby itself is compiled to write them to the stack; extensions get the same from `casts::spill` after linking, which writes every 32-bit variable and waiting operand to the stack around calls. `rbconfig.rb` asks for it with `-Wl,--pointers-on-stack`. Without it, objects that only an extension holds are thrown away and replaced by others, silently.
- **`libruby-static.a` has names only.** `mkmf` links little programs with it to find out which functions there are. Ruby's real library would add 7 MB to the package for that.
- **What `configure` needs.** Extensions bring C libraries with `configure` scripts, made years ago for other systems:
  - `/etc/config.site`, which all of them read (`CONFIG_SITE`), names the system `wasm32-unknown-linux-musl` and the compiler for Linux. Old copies of `config.guess` do not know WebAssembly.
  - `uname` and `nproc` answer as URE's kernel does to Linux programs. Before, `uname` said `wasi` and `nproc` 1.
  - `ld` exists, and says of itself what Libtool looks for before it makes shared libraries.
  - `cc` compiles assembler files, prints its target, and accepts `--target` twice.
- **A package `autotools`** with m4, Autoconf, Automake, Libtool and pkgconf, for `phpize` and for projects from their repositories. Autoconf and Automake need the package `perl`.

## Limits

- **LLVM 22's linker crashes** over the debugging information of objects compiled with `-g -fPIC` that define a global variable, when they go into a program. `cc` notices, warns, and links again without debugging information.
- Plain `cc` still makes WASI programs. Build scripts that call it by that name instead of asking `$CC`, `perl`, `php-config` or `rbconfig` get a program that cannot do everything (the gem `sqlite3` fails there).
- The gem `ffi` needs libffi, which on WebAssembly is written for Emscripten.
- Programs cannot name a shared library when they are linked, so `configure` makes static ones unless told `--enable-shared`.
- Large packages take minutes to compile: `DBD::SQLite` with all of SQLite about two and a half, `nokogiri` with libxml2 and libxslt more than eight.

## Tested

`tests/browser/perl.test.mjs`, `php.test.mjs` and `ruby.test.mjs` compile an extension in both builds: exceptions through C, callbacks, state in children, programs started from callbacks, C++ (Ruby), and for Ruby objects that only C holds while the collector runs, also under `GC.stress`. `autotools.test.mjs` takes a project from `configure.ac` to `make install`, and a PHP extension through `phpize` and `make test`. The matrix lists the packages from CPAN and RubyGems that were installed by hand.

## Rejected

- Preparing every library with Asyncify, so that `fork` works anywhere: twice the code for each extension, and Binaryen would have to be in URE.
- Telling Ruby's collector never to free anything while an extension runs: programs that spend their time in extensions would grow without end.
