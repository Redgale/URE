# strip.sh <Microsoft's SDK> <work> <new folder>: the framework, ASP.NET Core and the SDK without machine code (portable.cs).
set -e; D=$1 W=$2 O=$3; ours=$(cd "$(dirname "$0")" && pwd); sdk=$(echo "$D"/sdk/10*); mkdir -p "$W"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_CLI_HOME=$W/home
"$D/dotnet" exec "$sdk/Roslyn/bincore/csc.dll" -noconfig -nostdlib -nologo -nullable:enable -unsafe -optimize -out:"$W/portable.dll" $(for r in "$D"/packs/Microsoft.NETCore.App.Ref/10.0.16/ref/net10.0/*.dll; do echo "-r:$r"; done) "$ours/portable.cs"
cp "$sdk/dotnet.runtimeconfig.json" "$W/portable.runtimeconfig.json"
"$D/dotnet" exec "$W/portable.dll" "$D/shared/Microsoft.NETCore.App/10.0.16" "$O/net"; "$D/dotnet" exec "$W/portable.dll" "$sdk" "$O/sdk"; "$D/dotnet" exec "$W/portable.dll" "$D/shared/Microsoft.AspNetCore.App" "$O/asp"
