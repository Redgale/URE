# build.sh <ICU's source folder> <c++> <new folder>: ICU as include/, lib/lib{icuuc,icui18n,icudata}.a and icudt79l.dat. The data stays a file, in
# /usr/share/icu/79.1, as with --with-data-packaging=archive; the library icudata only says that it has none.
set -e; I=$1 CXX=$2 O=$3; mkdir -p "$O/include/unicode" "$O/lib" "$O/obj"
for d in common i18n; do cp "$I/$d"/unicode/*.h "$O/include/unicode/"; done
F="-O2 -std=c++17 -fno-exceptions -DNDEBUG -DU_STATIC_IMPLEMENTATION -DU_ATTRIBUTE_DEPRECATED= -DICU_DATA_DIR=\"/usr/share/icu/79.1\" -I$I/common -I$I/i18n -Wno-deprecated-declarations"
of() { while read -r f; do o=$O/obj/$1-${f%.cpp}.o; echo "'$CXX' $(printf %q "$F $3" | sed 's/\\ / /g') -c '$I/$2/$f' -o '$o'"; done; }
{ of uc common -DU_COMMON_IMPLEMENTATION < "$I/common/sources.txt"; of i18n i18n -DU_I18N_IMPLEMENTATION < "$I/i18n/sources.txt"; echo stubdata.cpp | of data stubdata; } | xargs -P "$(nproc)" -d '\n' -I{} sh -c '{}'
llvm-ar rcs "$O/lib/libicuuc.a" "$O"/obj/uc-*.o; llvm-ar rcs "$O/lib/libicui18n.a" "$O"/obj/i18n-*.o; llvm-ar rcs "$O/lib/libicudata.a" "$O"/obj/data-*.o
cp "$I/data/in/icudt79l.dat" "$I/../LICENSE" "$O/"; rm -r "$O/obj"
