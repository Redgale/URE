# Plan: extensions in C for Ruby, Perl and PHP (branch `dev/extensions`)

Goal: `gem install`, `cpan` and `phpize` build and load extensions with C in URE, as `pip` (Python) and `install.packages` (R, ADR 0055) do. Python needs nothing: it is a WASI program and has loaded extensions since it came.

What makes these three different: they are prepared for `fork` (ADR 0047).

## 1. A child has its parent's libraries

A child starts as a new instance of the program, and the parent's memory is copied over it. What the loader added lies outside that memory: instances of libraries, places in the table, addresses in `GOT` variables.

- `dl.js` keeps, for each library, its compiled module, its place in memory, the start of its part of the table, and what each of its imports was bound to; and for every other place in the table which library's function it holds.
- The child links the same modules in the same order at the same places **before** the memory is copied, because linking writes the data's first values and clears the rest. Then it fills the table.
- The child must not run constructors again.
- A `fork` with a library's function on the stack cannot work, as Asyncify does not know those functions. The runtime sees them in the browser's stack trace (another module), and `fork` ends the program with a message that says so. Nothing else is right: going on would return into the middle of the library.
- Places that `ffi.js` made are not copied either (already so): the same list can hold them.

Test first: `tests/fixtures/linux/` program that loads a library, forks, and calls it in both, also through a pointer taken before; a library loaded after a fork; a child of a child.

## 2. `-rdynamic` for programs with Asyncify

`linux-cc-forks` with the options that `linux-cc -rdynamic` has. Its C library uses the older exceptions; libraries made in URE use the new ones. Both are the same tags, so a `longjmp` through both should work: to be tried first, since everything depends on it.

## 3. Perl, then PHP

- Perl: `DynaLoader` with `dl_dlopen.xs`, `Config.pm` with `cc`, `ld`, `lddlflags`, `ccdlflags`. By hand over the network: `JSON::XS`, `List::MoreUtils::XS`, `DBI`, `DBD::SQLite`.
- PHP: `phpize` needs autoconf and m4, which URE lacks. First `php-config` and an extension built by `cc` alone.

## 4. Ruby

- `mkmf` with `rbconfig.rb` for URE's `cc`. By hand: `json`, `bcrypt`, `racc`, `bigdecimal`, `nokogiri` (large).
- **The garbage collector looks for pointers on the stack.** A library's own variables live in WebAssembly's locals, where it cannot see them, so an object that only an extension holds would be freed. Ruby itself is built with Binaryen's `--spill-pointers`, which URE does not have. `crates/casts` gets a pass for libraries: each function writes its parameters, and what calls return, to its own part of the C stack. Test: an extension that holds the only reference while it makes many objects under `GC.stress`.

## 5. Later

Node-API and `node-gyp`; programs that name a library when they are linked; `dladdr` for functions; `cc` for Linux by default.
