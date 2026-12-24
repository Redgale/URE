# Writes calls.c: a function for each native signature that managed code calls, and a supply of functions for callbacks of each.
import sys, itertools
T={'V':'void','I':'int32_t','L':'int64_t','F':'float','D':'double'}
found=[l.split()[0] for l in open(sys.argv[1])]; back={l.split()[0] for l in open(sys.argv[1]) if l.split()[1]=='callback'}
s=set(found)
for r in 'VIL':
    for n in range(17): s.add(r+'I'*n)
    for n in range(7): s.update(r+''.join(p) for p in itertools.product('IL',repeat=n))
for r in 'VIDF':
    for n in range(5):
        for k in ('ID','IF'): s.update(r+''.join(p) for p in itertools.product(k,repeat=n))
s=sorted(x for x in s if len(x)<31)
for r in 'VIL':
    for n in range(9): back.add(r+'I'*n)
back.update(r+''.join(p) for r in 'VI' for n in range(5) for p in itertools.product('IL',repeat=n)); back.update(['DDD','VDD','DD','VD','VID','VIID','IDD','VF','FF','VIF']); back=sorted(b for b in back if len(b)<31)
o=['/* Written by calls.py. */','#include <stdint.h>','#include <stdlib.h>','#include <string.h>','#include <pthread.h>','typedef struct A A;','int mono_wasm_interp_method_args_get_iarg(A*,int); int64_t mono_wasm_interp_method_args_get_larg(A*,int); float mono_wasm_interp_method_args_get_farg(A*,int); double mono_wasm_interp_method_args_get_darg(A*,int); void **mono_wasm_interp_method_args_get_retval(A*);']
for x in s:
    i=f=0; a=[]
    for c in x[1:]:
        if c in 'IL': a.append(f'mono_wasm_interp_method_args_get_{c.lower()}arg(m,{i})'); i+=1+(c=='L')
        else: a.append(f'mono_wasm_interp_method_args_get_{c.lower()}arg(m,{f})'); f+=1
    call=f"(({T[x[0]]}(*)({', '.join(T[c] for c in x[1:]) or 'void'}))f)({', '.join(a)})"
    o.append(f"static void native_call_{x}(void *f, A *m) {{ {call+';' if x[0]=='V' else f'{T[x[0]]} r = {call}; *({T[x[0]]}*)mono_wasm_interp_method_args_get_retval(m) = r;'} }}")
o.append('static const struct { const char *s; void *f; } calls[] = {'+', '.join(f'{{"{x}", (void*)native_call_{x}}}' for x in s)+'};')
o.append('static int by(const void *k, const void *e) { return strcmp(k, *(const char**)e); }')
o.append('void *ure_call_of(char *s) { void **m = bsearch(s, calls, sizeof calls / sizeof *calls, sizeof *calls, by); return m ? m[1] : 0; }')
o.append('''typedef struct { void *f, *arg; unsigned shape; } Entry;
typedef void *P;
/* Enters the interpreter: the place for the result, if there is one, and that of each parameter. */
static void enter(Entry *e, void *res, int n, P *p) {
  P a[34], x = e->arg; int c = 0; if (res) a[c++] = res; for (int i = 0; i < n; i++) a[c++] = e->shape >> i & 1 ? *(P*)p[i] : p[i];
  int returns = res || e->shape >> 31; /* A structure as the result has its place first among the parameters. */
  if (c - returns > 8) { ((void(*)(P, P, P*, P))e->f)(0, returns ? a[0] : 0, a + returns, x); return; }
  switch (c) {
'''+'\n'.join(f"  case {n}: ((void(*)({', '.join(['P']*(n+1))}))e->f)({''.join(f'a[{i}], ' for i in range(n))}x); break;" for n in range(10))+"\n  }\n}")
def supply(b): return 64 if len(b)<=5 and set(b[1:])<={'I'} else 16
for b in back:
    N=supply(b); o.append(f'static Entry e_{b}[{N}];'); n=len(b)-1
    for k in range(N):
        ps=', '.join(f'{T[c]} a{i}' for i,c in enumerate(b[1:])) or 'void'; res=b[0]!='V'
        o.append(f"static {T[b[0]]} b_{b}_{k}({ps}) {{ {T[b[0]]+' r = 0; ' if res else ''}{'P p[] = { '+', '.join(f'&a{i}' for i in range(n))+' }; ' if n else ''}enter(e_{b} + {k}, {'&r' if res else '0'}, {n}, {'p' if n else '0'});{' return r;' if res else ''} }}")
    o.append(f'static void *const t_{b}[{N}] = {{'+', '.join(f'(void*)b_{b}_{k}' for k in range(N))+'};')
o.append('static struct { const char *s; Entry *e; void *const *t; int most, used; } backs[] = {'+', '.join(f'{{"{b}", e_{b}, t_{b}, {supply(b)}}}' for b in back)+'};')
o.append('''static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
/* A function that native code can call with this signature, which passes the call on. None when there are too many. */
void *ure_callback_of(const char *s, unsigned shape, void **descriptor) {
  void *r = 0; int i; for (i = 0; i < (int)(sizeof backs / sizeof *backs) && strcmp(backs[i].s, s); i++);
  if (i == sizeof backs / sizeof *backs) return 0;
  pthread_mutex_lock(&lock); if (backs[i].used < backs[i].most) { backs[i].e[backs[i].used] = (Entry){ descriptor[0], descriptor[1], shape }; r = backs[i].t[backs[i].used++]; } pthread_mutex_unlock(&lock); return r;
}''')
open(sys.argv[2],'w').write('\n'.join(o)+'\n'); print(len(s),'calls,',len(back),'callbacks')
