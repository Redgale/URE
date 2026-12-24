# libc.py <compiler> <out.c>: the C library's functions by name, for DllImport("libc").
import subprocess,sys,re,glob,os
cc,out=sys.argv[1:]; text=open(cc).read(); musl=re.search(r"-isystem '([^']+)/include'",text)[1]
names=set(re.findall(r' [TW] ([a-z][A-Za-z0-9_]*)$',subprocess.run(['llvm-nm','--defined-only',musl+'/lib/libc.a'],capture_output=True,text=True).stdout,re.M))
heads=['aio.h','arpa/inet.h','ctype.h','dirent.h','dlfcn.h','errno.h','fcntl.h','fnmatch.h','ftw.h','getopt.h','glob.h','grp.h','iconv.h','ifaddrs.h','inttypes.h','langinfo.h','libgen.h','locale.h','malloc.h','math.h','mntent.h','mqueue.h','net/if.h','netdb.h','netinet/in.h','poll.h','pthread.h','pty.h','pwd.h','regex.h','resolv.h','sched.h','search.h','semaphore.h','shadow.h','signal.h','spawn.h','stdio.h','stdlib.h','string.h','strings.h','sys/auxv.h','sys/epoll.h','sys/eventfd.h','sys/file.h','sys/fsuid.h','sys/inotify.h','sys/ioctl.h','sys/mman.h','sys/mount.h','sys/msg.h','sys/prctl.h','sys/random.h','sys/resource.h','sys/select.h','sys/sem.h','sys/sendfile.h','sys/shm.h','sys/signalfd.h','sys/socket.h','sys/stat.h','sys/statfs.h','sys/statvfs.h','sys/syscall.h','sys/sysinfo.h','sys/time.h','sys/timerfd.h','sys/times.h','sys/uio.h','sys/utsname.h','sys/wait.h','sys/xattr.h','syslog.h','termios.h','time.h','uchar.h','unistd.h','utime.h','utmp.h','wchar.h','wctype.h']
head='#define _GNU_SOURCE\n#undef NDEBUG\n'+''.join(f'#include <{h}>\n' for h in heads)
# Those with varying arguments, whose callers name three or so.
VARY={'open':('int','const char *a, int b, int c','a, b, c'),'openat':('int','int a, const char *b, int c, int d','a, b, c, d'),'fcntl':('int','int a, int b, long c','a, b, c'),'ioctl':('int','int a, int b, long c','a, b, c'),'prctl':('int','int a, long b, long c, long d, long e','a, b, c, d, e'),
 'syscall':('long','long a, long b, long c, long d, long e, long f, long g','a, b, c, d, e, f, g'),'printf':('int','const char *a, long b, long c, long d, long e','a, b, c, d, e'),'syslog':('void','int a, const char *b, long c, long d, long e','a, b, c, d, e'),
 'sprintf':('int','char *a, const char *b, long c, long d, long e','a, b, c, d, e'),'snprintf':('int','char *a, size_t b, const char *c, long d, long e, long f','a, b, c, d, e, f'),'mremap':('void *','void *a, size_t b, size_t c, int d, void *e','a, b, c, d, e')}
LEAVE={'fork','vfork','gets','setjmp','longjmp','sigsetjmp','siglongjmp','main','clone','tmpnam','mktemp','tempnam','tmpnam_r'}
names={n for n in names if n not in LEAVE and n not in VARY}
varied=re.compile(r'\.\.\.\)')
def bad(ns):
    src=head+''.join(f'__typeof__({n}) *p_{n} = {n};\n' for n in sorted(ns)); r=subprocess.run([cc,'-c','-x','c','-','-o','/dev/null','-ferror-limit=0','-Werror=implicit-function-declaration'],input=src,capture_output=True,text=True).stderr
    first=src.splitlines(); return {m[1] for l in re.findall(r'^<stdin>:(\d+):\d+: (?:error|warning)',r,re.M) if (m:=re.match(r'__typeof__\((\w+)\)',first[int(l)-1]))}
names-=bad(names)
# Which of the rest take varying arguments: they cannot be called like others.
src=head+''.join(f'__typeof__({n}) *p_{n} = {n};\n' for n in sorted(names)); ast=subprocess.run([cc,'-c','-x','c','-','-o','/dev/null','-Xclang','-ast-dump'],input=src,capture_output=True,text=True).stdout
varying={m for m in re.findall(r"FunctionDecl .* (\w+) '[^']*\.\.\.\)[^']*'",ast)}; names-=varying
o=['/* Written by libc.py. */',head]+[f'static {r} v_{n}({p}) {{ {"" if r=="void" else "return "}{n}({a}); }}' for n,(r,p,a) in VARY.items()]
o.append('static const struct { const char *n; const void *f; } all[] = {\n'+',\n'.join(f'{{"{n}", (void*){"v_"+n if n in VARY else n}}}' for n in sorted(names|set(VARY)))+'};')
o.append('static int by(const void *k, const void *e) { return strcmp(k, *(const char**)e); }\nconst void *ure_libc_function(const char *n) { const void **r = bsearch(n, all, sizeof all / sizeof *all, sizeof *all, by); return r ? r[1] : 0; }')
open(out,'w').write('\n'.join(o)+'\n'); print(len(names)+len(VARY),'functions; left out for varying arguments:',' '.join(sorted(varying)))
