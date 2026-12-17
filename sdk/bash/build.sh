#!/bin/sh
# How this Bash was built: on a Linux machine with a C compiler and make. The same is in crates/xtask/src/unix.rs.
# bash-5.3.20.tar is GNU's Bash 5.3 with its official patches 1 to 20, without manuals, translations, examples and tests.
#
# CC must be a Clang that compiles and links for URE. With URE's sdk/libc and wasi-sdk 33 that is
#   clang --target=wasm32-wasip1 -O2 -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_GNU_SOURCE
#     -mexception-handling -mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh=true
# and for linking also
#     -Wl,--stack-first,--export=__stack_pointer,-z,stack-size=8388608
#     -lure -lsetjmp -lc-printscan-long-double -lwasi-emulated-signal -lwasi-emulated-process-clocks
set -e
tar xf bash-5.3.20.tar
patch -p1 -d bash-5.3 < ure.patch
mkdir -p build
cd build
../bash-5.3/configure --build=x86_64-pc-linux-gnu --host=wasm32-unknown-wasi --without-bash-malloc --disable-nls --disable-net-redirections
sh ../config.sh config.h
make CC_FOR_BUILD="gcc -std=gnu17" CFLAGS="-w -std=gnu23 -DNEED_EXTERN_PC" bash
# fork() needs a program that can save and restore its call stack. Binaryen 133 adds that.
wasm-opt --enable-exception-handling --enable-bulk-memory --enable-bulk-memory-opt --enable-mutable-globals --enable-sign-ext \
	--enable-nontrapping-float-to-int --enable-multivalue --enable-reference-types -O2 --strip-debug \
	--asyncify --pass-arg=asyncify-imports@ure_v0.fork bash -o ../bash.wasm
