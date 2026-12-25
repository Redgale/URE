#!/bin/sh
# Builds GNU's text and file tools, xz and bzip2 for Linux on WebAssembly, unchanged, from their sources in the current folder.
# CC names the compiler: URE's cc, or what `cargo xtask linux-cc` prints. In URE itself, `./configure && make` in each folder does as well.
set -e
: "${CC:=cc}" "${JOBS:=4}"
export CC AR="${AR:-llvm-ar}" RANLIB="${RANLIB:-llvm-ranlib}" NM="${NM:-llvm-nm}" CFLAGS=-O2 LDFLAGS=-Wl,--strip-all
# What a computer that cannot run the programs cannot find out: the stack grows down, and musl's strcasecmp works.
export sv_cv_stack_direction=-1 sv_cv_stack_direction_msg='grows down' ac_cv_c_stack_direction=-1 FORCE_UNSAFE_CONFIGURE=1 gl_cv_func_strcasecmp_works=yes
mkdir -p bin
# The packages do not need each other, so all are built at once. What one prints appears if it fails.
jobs=''
one() { all "$@" > "$(echo $1).log" 2>&1 & jobs="$jobs $!:$(echo $1)"; }
# The headers that a folder makes come first: only `make all` would see to that.
made() { printf 'include Makefile\nmade-first: $(BUILT_SOURCES)\n' | make -j"$JOBS" -C "$1" -f - made-first; }
all() {
  folder=$1 options=$2 places=$3 programs=$4
  (cd "$folder"
  # The probes are only linked, which needs none of the compiler's last steps.
  STRICT_CALLS=1 ./configure --build=x86_64-pc-linux-gnu --host=wasm32-unknown-linux-musl --prefix=/usr --localstatedir=/var/lib --disable-nls --disable-dependency-tracking $options
  for p in $places; do made "${p%%:*}"; make -j"$JOBS" -C "${p%%:*}" ${p#*:}; done)
  for p in $programs; do cp "$folder/$p" bin/; done
}
one grep-* '' 'lib:all src:grep' src/grep
one sed-* '' '.:sed/sed' sed/sed
one diffutils-* '' 'lib:all src:all' 'src/diff src/cmp src/diff3 src/sdiff'
one findutils-* '' 'gl:all lib:all find:find xargs:xargs' 'find/find xargs/xargs'
one gawk-* '--disable-extensions --disable-mpfr --without-readline' 'support:all .:gawk' gawk
one tar-* '' 'gnu:all lib:all src:tar' src/tar
# With this it is also gunzip and zcat, by the name. They are scripts otherwise.
one gzip-* CPPFLAGS=-DGNU_STANDARD=0 'lib:all .:gzip' gzip
one patch-* '' 'lib:all src:patch' src/patch
coreutils() {
  # Each command as a program of its own: a small one starts sooner than one that contains all.
  names='[ b2sum base32 base64 basename basenc cat chgrp chmod chown chroot cksum comm cp csplit cut date dd df dir dircolors dirname du echo env expand expr factor false fmt fold ginstall groups head hostid id join link ln logname ls md5sum mkdir mkfifo mknod mktemp mv nice nl nohup nproc numfmt od paste pathchk pinky pr printenv printf ptx pwd readlink realpath rm rmdir seq sha1sum sha224sum sha256sum sha384sum sha512sum shred shuf sleep sort split stat stty sum sync tac tail tee test timeout touch tr true truncate tsort tty uname unexpand uniq unlink users vdir wc who whoami yes'
  all coreutils-* '--enable-no-install-program=stdbuf,hostname,kill,uptime,chcon,runcon' '' ''
  (cd coreutils-*
  made .
  for n in $names; do echo "src/$n"; done | xargs make -j"$JOBS"
  for n in $names; do case $n in ginstall) cp src/ginstall ../bin/install;; *) cp "src/$n" ../bin/;; esac; done)
}
coreutils > coreutils.log 2>&1 & jobs="$jobs $!:coreutils"
one xz-* '--disable-shared --disable-scripts --disable-doc --disable-lzmadec --disable-lzmainfo --disable-xzdec --disable-lzma-links' 'src/liblzma:all src/xz:xz' src/xz/xz
bzip2() { cd bzip2-* && make CC="$CC" AR="$AR" RANLIB="$RANLIB" CFLAGS="-O2 -D_FILE_OFFSET_BITS=64" LDFLAGS="$LDFLAGS" bzip2 && cp bzip2 ../bin/; }
bzip2 > bzip2.log 2>&1 & jobs="$jobs $!:bzip2"
for p in $jobs; do wait "${p%%:*}" || { grep -B 3 -A 3 -i "error" "${p#*:}.log" | tail -n 30 >&2; exit 1; }; done
