#!/bin/bash
# native.sh <R's source> <LLVM's release with flang>: R for this computer, in the current folder. It prepares R's packages, which R does with itself, and tests compare with it.
set -e
"$1/configure" CC=clang CXX=clang++ FC="$2/bin/flang" --without-x --with-cairo=no --without-tcltk --without-recommended-packages --disable-java --disable-nls --without-ICU --with-blas=no --with-lapack=no --without-readline > configure.log
make -j"$(nproc)" > make.log
# The folder gets its name only when all is done.
sed -i 's#^R_HOME_DIR=.*#R_HOME_DIR=$(cd "$(dirname "$0")/.." \&\& pwd)#' bin/R
