#!/bin/sh
# What perl-cross asks `readelf --syms`: the sizes of the variables in an object file, here a WebAssembly one.
llvm-readobj --symbols "$2" | awk '/Name:/ { n = $2 } /Size:/ { print "1: 00000000 " (/0x/ ? strtonum($2) : $2) " OBJECT GLOBAL " n }'
