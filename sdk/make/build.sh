#!/bin/sh
# How this GNU make was built. Unpacking needs tar and patch, which URE does not have yet: do that elsewhere, or by hand.
# `cc` is the one of URE's clang package. `cargo xtask packages` does the same with another machine's Clang.
set -e
tar xzf make-4.4.1.tar.gz
cp config.h make-4.4.1/src/config.h
# ure.patch changes one line of src/dir.c: struct dirent ends with an array of unknown size here.
patch -p1 -d make-4.4.1 < ure.patch
cd make-4.4.1
cp lib/fnmatch.in.h lib/fnmatch.h
cp lib/glob.in.h lib/glob.h
FILES=
for f in ar arscan commands default dir expand file function getopt getopt1 guile hash implicit job load loadapi main misc output posixos read remake remote-stub rule shuffle signame strcache variable version vpath; do FILES="$FILES src/$f.c"; done
for f in concat-filename findprog-in fnmatch getloadavg glob; do FILES="$FILES lib/$f.c"; done
cc -O2 -w -DHAVE_CONFIG_H '-DLIBDIR="/usr/lib"' '-DINCLUDEDIR="/usr/include"' '-DLOCALEDIR="/usr/share/locale"' -Isrc -Ilib $FILES -o ../make
