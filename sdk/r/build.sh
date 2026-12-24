#!/bin/bash
# build.sh <R's source> <LLVM's release with flang> <libraries> <native R> <cc> <c++> <work> <out>: R for URE's Linux target, laid out as below /usr/lib/R.
set -e
here=$(cd "$(dirname "$0")" && pwd) source=$1 llvm=$2 libs=$3 native=$4 cc=$5 cxx=$6 work=$7 out=$8 jobs=-j$(nproc)
mkdir -p "$work/ure" "$out"
export FLANG=$llvm/bin/flang
# As in native.sh.
common="--without-x --with-cairo=no --without-tcltk --without-recommended-packages --disable-java --disable-nls --without-ICU --with-blas=no --with-lapack=no --without-readline"

cp "$here/dynload.c" "$source/src/unix/dynload.c"
export URE_CC=$cc CC=$cc LD=$(sed -n "s/.*--ld-path=\([^ ]*\).*/\1/p" "$cc" | head -1 | tr -d "'") STRICT_CALLS=1
cd "$work/ure"; mkdir -p lib modules library bin
# Clang takes numbers that do not fit for impossible, unless told; R's source relies on what processors do with them.
CXX=$cxx FC=$here/fc AR=llvm-ar RANLIB=llvm-ranlib NM=llvm-nm CFLAGS="-O2 -fwrapv -fno-strict-float-cast-overflow" CXXFLAGS=-O2 FFLAGS=-O2 FCFLAGS=-O2 \
CPPFLAGS=-I$libs/include LDFLAGS=-L$libs/lib PKG_CONFIG_LIBDIR=$libs/lib/pkgconfig CURL_CONFIG=$libs/bin/curl-config FC_LEN_T="long long" FLIBS=" " SHLIB_LDFLAGS=-shared SHLIB_CXXLDFLAGS=-shared PROBES_ONLY_LINK=1 \
PAGER=less R_BROWSER=xdg-open EDITOR=vi \
"$source/configure" --build=x86_64-pc-linux-gnu --host=wasm32-unknown-linux-musl --prefix=/usr --libdir=/usr/lib $common --disable-openmp --disable-BLAS-shlib --without-aqua --disable-R-profiling --with-internal-tzcode \
  $(grep -v '^#' "$here/answers") ac_cv_fc_dummy_main=none ac_cv_f77_dummy_main=none SHLIB_LD="$here/shlib" > configure.log
cp "$native/src/include/Rversion.h" src/include/
cp -r "$native/share" "$native/doc" .
make_in() { make $jobs -C "src/$1" "${@:2}" >> make.log 2>&1; }
for d in include extra/tre extra/xdr extra/tzone appl nmath unix; do make_in $d R; done
make_in extra/blas blas2.o cmplxblas2.o
# These two end with an error, as the program is linked, and the packages are installed, below and not by them.
make_in main -k R || true
packages="graphics grDevices grid methods parallel splines stats tools utils"
for m in internet lapack; do make_in modules/$m; done
for p in $packages; do
  # A name that stats has too.
  if [ $p = grid ]; then make_in library/$p/src -k PKG_CPPFLAGS="-I../../../include -DgetListElement=grid_getListElement" || true; else make_in library/$p/src -k || true; fi
done
$cc -O2 -c "$here/complex.c" -o complex.o
# -rdynamic: packages that R loads use its functions, and all of the C library.
$cc -O2 -rdynamic $(ls src/main/*.o src/appl/*.o src/unix/*.o src/nmath/*.o | grep -vE "/(Rscript|flexiblas)\.o$") $(for p in $packages; do echo src/library/$p/src/$p.so; done) complex.o \
  src/modules/internet/internet.so src/modules/lapack/lapack.so src/modules/lapack/libRlapack.so src/extra/blas/blas2.o src/extra/blas/cmplxblas2.o src/extra/tre/libtre.a src/extra/xdr/libxdr.a src/extra/tzone/libtz.a \
  -L$libs/lib -lcurl -lssl -lcrypto -lpcre2-8 -llzma -lbz2 -lz -lm -o R.bin
$cc -O2 -DHAVE_CONFIG_H -DR_HOME='"/usr/lib/R"' -Isrc/include -I"$source/src/include" "$source/src/unix/Rscript.c" -o Rscript

# The folder.
r=$out/R; mkdir -p $r/bin/exec $r/modules $r/doc
cp -r "$native/library" "$native/share" $r/
cp -r etc $r/; cp "$native/etc/repositories" $r/etc/; rm -f $r/etc/{javaconf,Makefile}
cp -r "$native/include" $r/; cp src/include/Rconfig.h $r/include/
for f in COPYING AUTHORS THANKS COPYRIGHTS KEYWORDS KEYWORDS.db CRAN_mirrors.csv BioC_mirrors.csv html; do [ ! -e "$source/doc/$f" ] || cp -r "$source/doc/$f" $r/doc/; done
cp "$native"/doc/NEWS*.rds $r/doc/
cp R.bin $r/bin/exec/R; cp Rscript $r/bin/Rscript
for s in "$native"/bin/*; do n=$(basename $s); case $n in exec|R|Rscript|libtool|config|javareconf|Rd2pdf|rtags) ;; *) cp $s $r/bin/;; esac; done
sed "s#^R_HOME_DIR=.*#R_HOME_DIR=/usr/lib/R#" src/scripts/R.sh > $r/bin/R; chmod 755 $r/bin/*
# What stands for the packages' compiled code (dynload.c).
find $r/library -name "*.so" -delete
for p in $packages; do mkdir -p $r/library/$p/libs; echo "This code is part of the program /usr/lib/R/bin/exec/R." > $r/library/$p/libs/$p.so; done
for m in internet lapack; do echo "This code is part of the program /usr/lib/R/bin/exec/R." > $r/modules/$m.so; done
echo 'TZDIR=${TZDIR-/usr/share/zoneinfo}' >> $r/etc/Renviron
# As Debian does: otherwise R asks for a mirror, and scripts cannot install packages.
echo 'local({ r <- getOption("repos"); r["CRAN"] <- "https://cloud.r-project.org"; options(repos = r) })' > $r/etc/Rprofile.site
# The compilers in URE. BLAS and LAPACK are in the program.
t=--target=wasm32-linux-musl
sed -i -E "s#^(CC|MAIN_LD|SHLIB_LD|DYLIB_LD) = .*#\1 = cc $t#; s#^(CXX[0-9]*|SHLIB_CXX[0-9]*LD) = .*#\1 = c++ $t#; s#^(BLAS_LIBS|LAPACK_LIBS|LIBR|FLIBS|LIBS|LDFLAGS|CPPFLAGS) =.*#\1 =#; s#^(AR|NM|RANLIB) = llvm-#\1 = #; s#^SED = .*#SED = sed#; s#^(C|CXX[0-9]*)PICFLAGS = .*#\1PICFLAGS = -fPIC#; s#^(FC|F77) =.*#\1 = false#; s#$cc#cc#g; s#$cxx#c++#g" $r/etc/Makeconf
sed -i "s#:*$libs/lib##g" $r/etc/ldpaths; sed -i "/^# configure /d" $r/etc/Makeconf
if grep -rIl -e "$work" -e "$source" -e "$native" -e "$(dirname "$libs")" $r/etc $r/bin; then echo "these files name folders of this computer" >&2; exit 1; fi
