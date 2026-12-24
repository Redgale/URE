# build.sh <patched source of dotnet/runtime> <Microsoft's SDK for this computer> <OpenSSL for URE> <ICU for URE> <cc> <c++> <work> <out>
# Makes out/dotnet (the host and Mono's interpreter in one program), out/apphost and out/System.Private.CoreLib.dll.
set -e; B=$1 SDK=$2 SSL=$3 ICU=$4 CC=$5 CXX=$6 W=$7 O=$8; ours=$(cd "$(dirname "$0")" && pwd); jobs=$(nproc); mkdir -p "$W" "$O"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_CLI_HOME=$W/home DOTNET_SKIP_FIRST_TIME_EXPERIENCE=1 DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE=1 DOTNET_GENERATE_ASPNET_CERTIFICATE=false
cross="-DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=wasm32 -DCMAKE_C_COMPILER=$CC -DCMAKE_CXX_COMPILER=$CXX -DCMAKE_AR=$(command -v llvm-ar) -DCMAKE_RANLIB=$(command -v llvm-ranlib) -DCMAKE_BUILD_TYPE=Release -DCMAKE_CROSSCOMPILING=1"
# What Microsoft's build system writes for all of it.
mkdir -p "$B/artifacts/obj"; echo 'static char sccsid[] __attribute__((used)) = "@(#)Version 10.0.16";' > "$B/artifacts/obj/_version.c"
printf '#define RuntimeFileMajorVersion 10\n#define RuntimeFileMinorVersion 0\n#define RuntimeFileBuildVersion 1626\n#define RuntimeFileRevisionVersion 0\n#define RuntimeProductMajorVersion 10\n#define RuntimeProductMinorVersion 0\n#define RuntimeProductPatchVersion 16\n' > "$B/artifacts/obj/runtime_version.h"

echo "CoreLib"; bash "$ours/corelib.sh" "$SDK" "$B" "$W/corelib" > "$W/corelib.log" 2>&1 || { grep error "$W/corelib.log" | head; exit 1; }
cp "$W/corelib/System.Private.CoreLib.dll" "$O/"

echo "Mono and the native libraries"
STRICT_CALLS=1 cmake -G Ninja -S "$B/src/mono" -B "$W/mono" $cross -DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY -DCMAKE_FIND_ROOT_PATH_MODE_LIBRARY=ONLY -DMONO_GC=sgen -DGC_SUSPEND=coop \
  -DENABLE_MINIMAL=jit,sgen_major_marksweep_conc,sgen_split_nursery,sgen_gc_bridge,sgen_toggleref,sgen_debug_helpers,sgen_binary_protocol,logging -DENABLE_LAZY_GC_THREAD_CREATION=1 -DSTATIC_COMPONENTS=1 -DDISABLE_EXECUTABLES=1 \
  -DDISABLE_SHARED_LIBS=1 -DDISABLE_EVENTPIPE=1 -DAOT_TARGET_TRIPLE= -DAOT_OFFSETS_FILE= > "$W/mono.log" 2>&1
cmake -G Ninja -S "$B/src/native/libs" -B "$W/libs" $cross -DCMAKE_BUILD_TYPE=RELEASE -DSTATIC_LIBS_ONLY=1 -DCMAKE_ICU_DIR="$ICU" -DCMAKE_STATIC_LIB_LINK=1 -DOPENSSL_ROOT_DIR="$SSL" -DOPENSSL_INCLUDE_DIR="$SSL/include" -DOPENSSL_CRYPTO_LIBRARY="$SSL/lib/libcrypto.a" \
  -DOPENSSL_SSL_LIBRARY="$SSL/lib/libssl.a" -DHAVE_CLOCK_REALTIME_EXITCODE=0 -DHAVE_SHM_OPEN_THAT_WORKS_WELL_ENOUGH_WITH_MMAP_EXITCODE=1 -DCLR_CMAKE_KEEP_NATIVE_SYMBOLS=true > "$W/libs.log" 2>&1
for p in mono libs; do STRICT_CALLS=1 ninja -C "$W/$p" -j"$jobs" >> "$W/$p.log" 2>&1 || { grep "error:" "$W/$p.log" | head; exit 1; }; done

echo "The host"; mkdir -p "$W/host"; cd "$W/host"
printf '#pragma once\n#define HOST_POLICY_PKG_NAME "static"\n#define HOST_POLICY_PKG_REL_DIR "static"\n#define REPO_COMMIT_HASH "static"\n#define FALLBACK_HOST_OS "linux"\n#define CURRENT_OS_NAME "linux"\n#define CURRENT_ARCH_NAME "wasm"\n' > configure.h
printf '#pragma once\n#define RuntimeProductVersion 10.0.16\n' > runtime_version.h; cp "$B/artifacts/obj/_version.c" .; printf '#pragma once\n#define HAVE_GETAUXVAL 1\n#define HAVE_DIRENT_D_TYPE 1\n' > config.h
# The native signatures that .NET's own libraries use, and the C library's functions for DllImport("libc").
refs=$(for r in "$SDK"/packs/Microsoft.NETCore.App.Ref/10.0.16/ref/net10.0/*.dll; do echo "-r:$r"; done); sdk=$(echo "$SDK"/sdk/10*); lister="$W/lister"; mkdir -p "$lister"
"$SDK/dotnet" exec "$sdk/Roslyn/bincore/csc.dll" -noconfig -nostdlib -nologo -nullable:enable -unsafe -optimize -out:"$lister/sigs.dll" $refs -r:"$sdk/System.Reflection.MetadataLoadContext.dll" "$ours/sigs.cs"
cp "$sdk/System.Reflection.MetadataLoadContext.dll" "$lister/"; cp "$sdk/dotnet.runtimeconfig.json" "$lister/sigs.runtimeconfig.json"
"$SDK/dotnet" exec "$lister/sigs.dll" "$O/System.Private.CoreLib.dll" "$SDK/shared/Microsoft.NETCore.App/10.0.16" "$SDK/shared/Microsoft.AspNetCore.App" "$sdk" > sigs.txt 2> sigs.log
python3 "$ours/calls.py" sigs.txt calls.c > calls.log; python3 "$ours/libc.py" "$CC" libc.c > libc.log
H=$B/src/native/corehost N=$B/src/native
F="-DFEATURE_STATIC_HOST=1 -DNATIVE_LIBS_EMBEDDED -DTARGET_LINUX -DTARGET_UNIX -DTARGET_WASM -DHAVE_GETAUXVAL=1 -O2 -std=c++17 -w -fno-rtti -I. -I$H -I$H/hostmisc -I$H/json -I$H/fxr -I$H/hostpolicy -I$H/apphost/static -I$N -I$N/external -I$N/libs/Common -I$N/public -I$N/libs/System.IO.Compression.Native"
for f in "$H"/{corehost,json_parser,host_startup_info,roll_forward_option,fx_definition,fx_reference,version_compatibility_range,runtime_config}.cpp "$H"/fxr/{command_line,corehost_init,hostfxr,fx_muxer,fx_resolver,fx_resolver.messages,framework_info,host_context,install_info,sdk_info,sdk_resolver,fx_ver}.cpp \
  "$H"/hostpolicy/{args,breadcrumbs,coreclr,deps_entry,deps_format,deps_resolver,hostpolicy_context,hostpolicy,hostpolicy_init,shared_store,version}.cpp "$H"/hostpolicy/static/coreclr_resolver.cpp "$H"/bundle/*.cpp "$H"/hostmisc/{trace,utils,pal.unix}.cpp \
  "$H"/apphost/static/{hostfxr_resolver,hostpolicy_resolver}.cpp "$ours/native.cpp"; do echo "$CXX $F -c $f -o $(basename "$f" .cpp).o"; done | xargs -P "$jobs" -d '\n' -I{} sh -c '{}'
for f in calls libc; do "$CC" -w -c $f.c -o $f.o; done
# Mono calls functions of the right type and has to be fast. What it calls for managed code may be of a type that differs a little.
LOOSE_IN=native_call_,do_icall "$CXX" -o "$O/dotnet" *.o "$W"/mono/mono/mini/lib{mono-wasm-nosimd,monosgen-2.0,mono-component-marshal-ilgen-static}.a "$W"/mono/mono/mini/libmono-component-{debugger,hot_reload,diagnostics_tracing}-stub-static.a \
  "$W/libs/System.Native/libSystem.Native.a" "$W/libs/System.IO.Compression.Native/libSystem.IO.Compression.Native.a" "$W/libs/System.Security.Cryptography.Native/libSystem.Security.Cryptography.Native.OpenSsl.a" \
  "$W"/libs/_deps/brotli-build/libbrotli{enc,dec,common}.a "$W/libs/_deps/fetchzlibng-build/libz.a" "$SSL"/lib/lib{ssl,crypto}.a "$W/libs/minipal/libminipal.a" "$W/libs/System.Globalization.Native/libSystem.Globalization.Native.a" "$ICU"/lib/libicu{i18n,uc,data}.a $(find "$W/mono" -name "libdn-containers*.a" | head -1)
"$CC" -Os -Wall -Werror "$ours/apphost.c" -o "$O/apphost"
