# corelib.sh <SDK> <patched source> <new folder>: System.Private.CoreLib as Mono wants it on Linux, without the build system of dotnet/runtime.
set -e; D=$1; B=$2/src; O=$3; mkdir -p $O; cd $O
SDK=$(echo $D/sdk/10*); CSC="$D/dotnet exec $SDK/Roslyn/bincore/csc.dll"; REF=$D/packs/Microsoft.NETCore.App.Ref/10.0.16; L=$B/libraries
echo 'global using System; global using System.Collections.Generic; global using System.IO; global using System.Linq; global using System.Threading; global using System.Threading.Tasks;' > usings.cs
if [ ! -f gen.dll ]; then
  G=$L/System.Private.CoreLib
  $CSC -noconfig -nostdlib -nologo -target:library -out:gen.dll -langversion:preview -nullable:enable -optimize -nowarn:CS3001 $(for r in $REF/ref/net10.0/*.dll $SDK/Roslyn/bincore/Microsoft.CodeAnalysis.dll $SDK/Roslyn/bincore/Microsoft.CodeAnalysis.CSharp.dll; do echo -r:$r; done) -define:STABILIZE_PACKAGE_VERSION \
   $G/gen/*.cs $G/src/System/Collections/Generic/ValueListBuilder.cs $G/src/System/Collections/Generic/ValueListBuilder.Pop.cs usings.cs
fi
$D/dotnet msbuild $B/mono/System.Private.CoreLib/System.Private.CoreLib.csproj -nologo -getItem:Compile -getProperty:DefineConstants -getProperty:NoWarn -p:ImportDirectoryBuildProps=false -p:ImportDirectoryBuildTargets=false -p:Platform=wasm -p:Configuration=Release \
  -p:NetCoreAppCurrent=net10.0 -p:LibrariesProjectRoot=$L/ -p:CoreLibSharedDir=$L/System.Private.CoreLib/src/ -p:TargetsUnix=true -p:TargetsLinux=true -p:FeaturePerfTracing=false -p:CoreClrProjectRoot=$B/coreclr/ -p:RuntimeBinDir=$O/bin/ > items.json
python3 -I - $L <<'P'
import json,sys,re,xml.etree.ElementTree as X
L=sys.argv[1]; j=json.load(open('items.json')); files=[i['FullPath'] for i in j['Items']['Compile']]
import os
miss=[f for f in files if not os.path.exists(f)]; assert not miss,miss[:5]
defs=j['Properties']['DefineConstants']
data=[(d.get('name'),d.find('value').text or '') for d in X.parse(L+'/System.Private.CoreLib/src/Resources/Strings.resx').getroot().findall('data')]
# What Arcade makes of the texts: a property for each.
out=['namespace System { internal static partial class SR { private static global::System.Resources.ResourceManager? s_resourceManager; internal static global::System.Resources.ResourceManager ResourceManager => s_resourceManager ??= new global::System.Resources.ResourceManager("System.Private.CoreLib.Strings", typeof(SR).Assembly);']
for n,v in data: out.append(f'internal static string @{re.sub("[^A-Za-z0-9_]","_",n)} => GetResourceString("{n}");')
open('SR.g.cs','w').write('#nullable enable\n'+'\n'.join(out)+'}}\n')
open('strings.txt','w',encoding='utf8').write('')
open('strings.resx.path','w').write(L+'/System.Private.CoreLib/src/Resources/Strings.resx')
open('corelib.rsp','w').write('\n'.join(['-define:'+defs+';NET;NET10_0;NET10_0_OR_GREATER;NET9_0_OR_GREATER;NET8_0_OR_GREATER;NET7_0_OR_GREATER;NET6_0_OR_GREATER;NET5_0_OR_GREATER']+['"'+f+'"' for f in files]))
P
# The resources, as a file that the compiler puts in.
cat > res.cs <<'C'
using System.Linq; using System.Xml.Linq;
var w = new System.Resources.ResourceWriter(args[1]);
foreach (var d in XDocument.Load(args[0]).Root!.Elements("data")) w.AddResource((string)d.Attribute("name")!, (string?)d.Element("value") ?? "");
w.Close();
C
R=$(for r in $REF/ref/net10.0/*.dll; do echo -r:$r; done)
[ -f res.dll ] || { $CSC -noconfig -nostdlib -nologo -out:res.dll -nullable:enable $R res.cs; cp $SDK/dotnet.runtimeconfig.json res.runtimeconfig.json; }
$D/dotnet exec res.dll $(cat strings.resx.path) System.Private.CoreLib.Strings.resources
# The public key that other assemblies know it by.
python3 -I - $D/shared/Microsoft.NETCore.App/10.0.16/System.Private.CoreLib.dll <<'P'
import sys,re
b=open(sys.argv[1],'rb').read(); i=b.index(bytes.fromhex('0024000004800000')); n=int.from_bytes(b[i+8:i+12],'little'); open('key.snk','wb').write(b[i:i+12+n])
P
cat > config.editorconfig <<'C'
is_global = true
build_property.InformationalVersion = 10.0.16
build_property.EnableUnsafeBinaryFormatterSerialization = false
C
cat > attrs.cs <<'C'
[assembly: System.Reflection.AssemblyVersion("10.0.0.0")]
[assembly: System.Reflection.AssemblyFileVersion("10.0.1626.0")]
[assembly: System.Reflection.AssemblyInformationalVersion("10.0.16")]
[assembly: System.Reflection.AssemblyProduct("Microsoft\u00ae .NET")]
[assembly: System.Reflection.AssemblyMetadata("Serviceable", "True")]
[assembly: System.Reflection.AssemblyMetadata("IsTrimmable", "True")]
C
A=$REF/analyzers/dotnet/cs
$CSC -noconfig -nostdlib -nologo -target:library -out:System.Private.CoreLib.dll -debug:portable -pdb:System.Private.CoreLib.pdb -langversion:preview -nullable:enable -unsafe+ -optimize+ -deterministic -runtimemetadataversion:v4.0.30319 -publicsign -keyfile:key.snk -features:strict \
  -nowarn:0419,0649,618,67,1591,1573,CS3021,CS8981,CA2255,SYSLIB1051,SYSLIB1092 -warnaserror- -analyzer:gen.dll -analyzer:$A/Microsoft.Interop.LibraryImportGenerator.dll -analyzer:$A/Microsoft.Interop.SourceGeneration.dll -analyzerconfig:config.editorconfig \
  -resource:System.Private.CoreLib.Strings.resources,System.Private.CoreLib.Strings.resources SR.g.cs attrs.cs @corelib.rsp
