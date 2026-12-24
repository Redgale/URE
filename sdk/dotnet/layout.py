# layout.py <Microsoft's SDK> <stripped copies> <folder with dotnet, apphost and System.Private.CoreLib.dll> <new folder>: puts dotnet together,
# copying only what is wanted.
import json,os,shutil,sys
M,P,O,R=sys.argv[1:]; assert not os.path.exists(R)
LANG={'cs','de','es','fr','it','ja','ko','pl','pt-BR','ru','tr','zh-Hans','zh-Hant'}
def leave(d,names):
    # Texts in other languages. A folder `cs` may also be about C#.
    texts=lambda q: all(f.endswith('.resources.dll') for _,_,fs in os.walk(q) for f in fs)
    out=[n for n in names if os.path.isdir(os.path.join(d,n)) and (n in LANG and texts(os.path.join(d,n)) or n in ('TestHostNetFramework',))]
    return out+[n for n in names if n=='createdump' or n.endswith('.so')]
F=R+'/shared/Microsoft.NETCore.App/10.0.16'; K=R+'/sdk/10.0.405'
shutil.copytree(P+'/net',F,ignore=leave); shutil.copytree(P+'/sdk',K,ignore=leave)
shutil.copytree(P+'/asp',R+'/shared/Microsoft.AspNetCore.App',ignore=leave)
# The packs that programs are compiled against, without what editors show about each function.
for n in ['Microsoft.NETCore.App.Ref','Microsoft.AspNetCore.App.Ref']: shutil.copytree(f'{M}/packs/{n}',f'{R}/packs/{n}',ignore=lambda d,ns: leave(d,ns)+[f for f in ns if f.endswith('.xml') and '/ref/' in d+'/'])
shutil.copytree(M+'/templates',R+'/templates')
for n in ['LICENSE.txt','ThirdPartyNotices.txt']: shutil.copy(M+'/'+n,R)
shutil.copy(O+'/dotnet',R); shutil.copy(O+'/System.Private.CoreLib.dll',F)
for p in [R+'/shared/Microsoft.AspNetCore.App/10.0.16/Microsoft.AspNetCore.App.deps.json',F+'/Microsoft.NETCore.App.deps.json']:
  j=json.loads(open(p).read().replace('linux-x64','linux-wasm'))
  for T in j['targets'].values():
    for l in T.values(): l.pop('native',None)
  j['runtimes']={'linux-wasm':['linux','unix-wasm','unix','any','base']}; json.dump(j,open(p,'w'),indent=2)
for d,_,ns in os.walk(K):
    for n in ns:
        if n.endswith('RuntimeIdentifierGraph.json'):
            p=os.path.join(d,n); j=json.load(open(p)); r=j['runtimes']; r['unix-wasm']={'#import':['unix']}; r['linux-wasm']={'#import':['linux','unix-wasm']}; json.dump(j,open(p,'w'),indent=1)

p=K+'/Microsoft.NETCoreSdk.BundledVersions.props'; t=open(p).read()
import re
t=t.replace('>linux-x64</NETCoreSdk','>linux-wasm</NETCoreSdk'); t,n=re.subn(r'(AppHostPackVersion="10\.0\.\d+"\s+AppHostRuntimeIdentifiers=")',r'\1linux-wasm;',t); assert n==1,n; open(p,'w').write(t)
p=K+'/.version'; t=open(p).read().replace('linux-x64','linux-wasm'); open(p,'w').write(t)
A=R+'/packs/Microsoft.NETCore.App.Host.linux-wasm/10.0.16/runtimes/linux-wasm/native'; os.makedirs(A); shutil.copy(O+'/apphost',A)
# Programs of the SDK itself that are app hosts for x86-64: URE's, with the name of their library written into it, as the SDK would.
host=open(O+'/apphost','rb').read(); mark=b'c3ab8ff13720e8ad9047dd39466b3c89'+b'74e592c2fa383d4a3960714caef0c4f2'; assert host.count(mark)==1
for d,_,ns in os.walk(R):
    for n in ns:
        p=os.path.join(d,n)
        if open(p,'rb').read(4)!=b'\x7fELF': continue
        if 'AppHostTemplate' in d: open(p,'wb').write(host); continue
        if n+'.dll' not in ns: raise SystemExit('a program for x86-64: '+p)
        name=(n+'.dll').encode(); open(p,'wb').write(host.replace(mark,name+bytes(len(mark)-len(name)))); os.chmod(p,0o755)
