/* POSIX and C11 threads that take turns. Each has a stack of its own, which the browser can suspend (JSPI); one runs until it has
   to wait for something, and crates/runtime/src/threads.js picks the next. No thread is interrupted between two instructions,
   so nothing here needs atomic operations. The types are those of the C library; what their numbers mean is decided here. */
#include "ure.h"
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <semaphore.h>
#include <stdarg.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <threads.h>
#include <time.h>
#include <unistd.h>

/* Variables of which every thread has its own (_Thread_local, thread_local) lie together, if the program was compiled with -matomics.
   Libraries come last when linking, so this one marks the end. */
static _Thread_local char block_end[1];
#define BLOCK ((char *)__builtin_wasm_tls_base())
extern char stack_low[] __asm__("__stack_low"), stack_high[] __asm__("__stack_high");
enum { KEYS = 128, DEFAULT_STACK = 1 << 20, WOKEN = 0, LATE = 1, SIGNALLED = 2 };
struct __pthread {
  void *(*run)(void *), *(*unused)(void);
  void *arg, *result, *memory, *low;
  size_t size;
  int error, done, detached, joining;
  struct __ptcb *cleanup;
  struct at_exit { struct at_exit *next; void (*f)(void *); void *object; } *exits;
  struct { void *value; int serial; } values[KEYS];
  void *handling[2];
  char name[16], *block;
  /* This thread's copies of the thread-local variables of libraries, by their number from __ure_library_tls. */
  char **libraries;
  int library_count;
  struct __pthread *next;
  int id;
};
static struct __pthread first = {.detached = 0}, *me = &first, *dead;
static int running = 1;
/* The exceptions that C++ is handling (libc++abi), which belong to a thread too. */
extern void **__cxa_get_globals(void) __attribute__((weak));
/* The serial number changes when a key is deleted, so that no thread keeps a value for its next user. */
static struct { int used, serial; void (*destroy)(void *); } keys[KEYS];

/* Before anything changes the variables: every new thread starts with the same values. */
static char *fresh;
static size_t size_of_block;
__attribute__((constructor(60))) static void keep(void) {
  first.block = BLOCK;
  size_of_block = block_end - BLOCK;
  if ((fresh = malloc(size_of_block + 1))) memcpy(fresh, BLOCK, size_of_block);
}
/* Called by the runtime when another thread goes on. Returns where its variables are, for __tls_base. */
extern volatile int ure_poll_soon;
__attribute__((export_name("ure_thread_hurry"))) void ure_thread_hurry(void) { ure_poll_soon = 1; }
__attribute__((export_name("ure_thread_enter"))) char *ure_thread_enter(struct __pthread *t) {
  if (!t) t = &first;
  if (t == me) return t->block;
  me->error = errno;
  if (__cxa_get_globals) { void **g = __cxa_get_globals(); memcpy(me->handling, g, sizeof me->handling); memcpy(g, t->handling, sizeof t->handling); }
  me = t;
  errno = t->error;
  return t->block;
}
static void bury(void) {
  for (struct __pthread *t; (t = dead);) {
    dead = t->next;
    for (int i = 0; i < t->library_count; i++) free(t->libraries[i]);
    free(t->libraries); free(t->memory); free(t);
  }
}

/* Thread-local variables of libraries (dl.c). Each thread gets its own copy of a library's, made from the values that the library
   was loaded with, the first time that the thread has its turn after that. The runtime then points the library's __tls_base at the
   copy of whichever thread runs. */
static struct { const char *image; size_t size, align; } *library_tls;
static int library_tls_count;
/* Keeps the first values of a library's variables, which lie at `at`. Returns the library's number for ure_thread_library, or -1. */
int __ure_library_tls(const char *at, size_t size, size_t align) {
  void *more = realloc(library_tls, (library_tls_count + 1) * sizeof *library_tls);
  char *image = malloc(size);
  if (more) library_tls = more;
  if (!more || !image) { free(image); return -1; }
  memcpy(image, at, size);
  library_tls[library_tls_count].image = image;
  library_tls[library_tls_count].size = size;
  library_tls[library_tls_count].align = align;
  return library_tls_count++;
}
/* Where the running thread's copy of library `n`'s variables is. If memory runs out, the thread uses the library's first copy. */
__attribute__((export_name("ure_thread_library"))) char *ure_thread_library(int n) {
  if (n < 0 || n >= library_tls_count) return NULL;
  if (n >= me->library_count) {
    char **more = realloc(me->libraries, library_tls_count * sizeof *more);
    if (!more) return (char *)library_tls[n].image;
    memset(more + me->library_count, 0, (library_tls_count - me->library_count) * sizeof *more);
    me->libraries = more;
    me->library_count = library_tls_count;
  }
  if (!me->libraries[n]) {
    size_t align = library_tls[n].align, size = (library_tls[n].size + align - 1) & ~(align - 1);
    if (!(me->libraries[n] = aligned_alloc(align, size))) return (char *)library_tls[n].image;
    memcpy(me->libraries[n], library_tls[n].image, library_tls[n].size);
  }
  return me->libraries[n];
}
static void finish(struct __pthread *t) {
  for (struct __ptcb *c; (c = t->cleanup);) { t->cleanup = c->__next; c->__f(c->__x); }
  for (struct at_exit *e; (e = t->exits);) { t->exits = e->next; e->f(e->object); free(e); }
  for (int round = 0, again = 1; again && round < PTHREAD_DESTRUCTOR_ITERATIONS; round++) {
    again = 0;
    for (int k = 0; k < KEYS; k++) { void *v = pthread_getspecific(k); t->values[k].value = NULL; if (v && keys[k].used && keys[k].destroy) { again = 1; keys[k].destroy(v); } }
  }
}
static void end(struct __pthread *t, void *result) {
  t->result = result;
  finish(t);
  t->done = 1;
  ure_thread_wake(&t->done, INT_MAX);
  if (--running == 1) ure_thread_wake(&running, 1);
  if (t->detached) { t->next = dead; dead = t; }
}
__attribute__((export_name("ure_thread_run"))) void ure_thread_run(struct __pthread *t) { end(t, t->run(t->arg)); }

/* ---- Threads ---- */
int pthread_create(pthread_t *restrict out, const pthread_attr_t *restrict a, void *(*run)(void *), void *restrict arg) {
  bury();
  enum { ALIGN = 64 };
  size_t size = a ? a->__u.__s[0] : 0;
  struct __pthread *t = fresh ? calloc(1, sizeof *t + size_of_block + ALIGN) : NULL;
  if (!t) return EAGAIN;
  char *given = a ? (char *)a->__u.__s[2] : NULL;
  if (!given && size <= 131072) size = DEFAULT_STACK;
  size = (size + 15) & ~(size_t)15;
  if (!given && !(t->memory = malloc(size + 16))) { free(t); return EAGAIN; }
  t->run = run; t->arg = arg; t->size = size; t->block = (char *)(t + 1) + ((uintptr_t)first.block - (uintptr_t)(t + 1)) % ALIGN; t->detached = a && a->__u.__i[3];
  t->low = given ? given - size : (void *)(((uintptr_t)t->memory + 15) & ~(uintptr_t)15);
  memcpy(t->block, fresh, size_of_block);
  if (ure_thread_start((char *)t->low + size, t) < 0) { free(t->memory); free(t); return EAGAIN; }
  static int started;
  t->id = ++started;
  running++;
  *out = t;
  return 0;
}
_Noreturn void pthread_exit(void *result) {
  if (me != &first) { end(me, result); ure_thread_exit(); }
  finish(me);
  while (running > 1) ure_thread_wait(&running, -1, 0);
  exit(0);
}
int pthread_timedjoin_np(pthread_t t, void **result, const struct timespec *until);
static double left(clockid_t clock, const struct timespec *until) {
  struct timespec now;
  if (!until) return -1;
  clock_gettime(clock, &now);
  double ms = (until->tv_sec - now.tv_sec) * 1e3 + (until->tv_nsec - now.tv_nsec) / 1e6;
  return ms > 0 ? ms : 0;
}
static int bad(const struct timespec *t) { return t && (t->tv_nsec < 0 || t->tv_nsec >= 1000000000); }
int pthread_timedjoin_np(pthread_t t, void **result, const struct timespec *until) {
  if (t == me) return EDEADLK;
  if (t->detached || t->joining || t == &first) return EINVAL;
  if (bad(until)) return EINVAL;
  t->joining = 1;
  while (!t->done) if (ure_thread_wait(&t->done, left(CLOCK_REALTIME, until), 0) == LATE) { t->joining = 0; return ETIMEDOUT; }
  if (result) *result = t->result;
  t->next = dead; dead = t;
  return 0;
}
int pthread_join(pthread_t t, void **result) { return pthread_timedjoin_np(t, result, NULL); }
int pthread_tryjoin_np(pthread_t t, void **result) { return t->done ? pthread_join(t, result) : EBUSY; }
int pthread_detach(pthread_t t) {
  if (t->detached || t->joining) return EINVAL;
  t->detached = 1;
  if (t->done) { t->next = dead; dead = t; }
  return 0;
}
pthread_t pthread_self(void) { return me; }
/* For Java, as this C library has no clocks for threads. */
double ure_thread_computed(pthread_t t) { double ms = ure_thread_ms(t); return ms < 0 ? 0 : ms; }
/* The first thread's number is the process's; the others have numbers no process has, as long as there are fewer than 65,536 processes. */
pid_t gettid(void) { return me == &first ? getpid() : 0x40000000 | (me->id % 16384) << 16 | (getpid() & 0xffff); }
int (pthread_equal)(pthread_t a, pthread_t b) { return a == b; }
int sched_yield(void) { ure_thread_yield(); return 0; }
int pthread_kill(pthread_t t, int n) { if (t->done) return ESRCH; return n && raise(n) ? errno : 0; }
int pthread_getattr_np(pthread_t t, pthread_attr_t *a) {
  char *low = t == &first ? stack_low : t->low, *high = t == &first ? stack_high : low + t->size;
  pthread_attr_init(a);
  a->__u.__s[0] = high - low; a->__u.__s[2] = (size_t)high; a->__u.__i[3] = t->detached;
  return 0;
}
/* Scheduling as Linux gives it to a user without privileges: the ordinary kind, at priority 0, and no real time. */
static int policy_error(int policy, const struct sched_param *p) {
  switch (policy & ~SCHED_RESET_ON_FORK) {
    case SCHED_OTHER: case SCHED_BATCH: case SCHED_IDLE: return p->sched_priority ? EINVAL : 0;
    case SCHED_FIFO: case SCHED_RR: return p->sched_priority < 1 || p->sched_priority > 99 ? EINVAL : EPERM;
  }
  return EINVAL;
}
int sched_get_priority_max(int policy) { return policy == SCHED_FIFO || policy == SCHED_RR ? 99 : policy == SCHED_OTHER || policy == SCHED_BATCH || policy == SCHED_IDLE ? 0 : (errno = EINVAL, -1); }
int sched_get_priority_min(int policy) { return policy == SCHED_FIFO || policy == SCHED_RR ? 1 : sched_get_priority_max(policy); }
int sched_getscheduler(pid_t pid) { return pid < 0 ? (errno = EINVAL, -1) : SCHED_OTHER; }
int sched_getparam(pid_t pid, struct sched_param *p) { if (pid < 0) { errno = EINVAL; return -1; } p->sched_priority = 0; return 0; }
int sched_setscheduler(pid_t pid, int policy, const struct sched_param *p) { int e = pid < 0 ? EINVAL : policy_error(policy, p); if (e) { errno = e; return -1; } return 0; }
int sched_setparam(pid_t pid, const struct sched_param *p) { return sched_setscheduler(pid, SCHED_OTHER, p); }
int pthread_getschedparam(pthread_t t, int *policy, struct sched_param *p) { (void)t; *policy = SCHED_OTHER; p->sched_priority = 0; return 0; }
int pthread_setschedparam(pthread_t t, int policy, const struct sched_param *p) { return t->done ? ESRCH : policy_error(policy, p); }
int pthread_setname_np(pthread_t t, const char *s) { if (strlen(s) > 15) return ERANGE; strcpy(t->name, s); return 0; }
int pthread_getname_np(pthread_t t, char *s, size_t n) { if (n <= strlen(t->name)) return ERANGE; strcpy(s, t->name); return 0; }
void _pthread_cleanup_push(struct __ptcb *c, void (*f)(void *), void *x) { *c = (struct __ptcb){f, x, me->cleanup}; me->cleanup = c; }
void _pthread_cleanup_pop(struct __ptcb *c, int run) { me->cleanup = c->__next; if (run) c->__f(c->__x); }

/* The calling thread's name, cut to 15 characters as Linux does. */
int prctl(int option, ...) {
  va_list a;
  va_start(a, option);
  char *s = option == PR_SET_NAME || option == PR_GET_NAME ? va_arg(a, char *) : NULL;
  va_end(a);
  if (option == PR_SET_NAME) { strncpy(me->name, s, 15); me->name[15] = 0; return 0; }
  if (option == PR_GET_NAME) { memcpy(s, me->name, 16); return 0; }
  errno = EINVAL;
  return -1;
}

/* What destroys the variables of a thread in C++. */
static void main_exits(void) { for (struct at_exit *e; (e = first.exits);) { first.exits = e->next; e->f(e->object); free(e); } }
int __cxa_thread_atexit_impl(void (*f)(void *), void *object, void *library) {
  struct at_exit *e = malloc(sizeof *e);
  if (!e) return -1;
  if (me == &first && !first.exits) atexit(main_exits);
  *e = (struct at_exit){me->exits, f, object}; me->exits = e;
  return 0;
}

/* ---- Once, and values by key ---- */
int pthread_once(pthread_once_t *o, void (*f)(void)) {
  while (*o == 1) ure_thread_wait(o, -1, 0);
  if (*o) return 0;
  *o = 1; f(); *o = 2;
  ure_thread_wake(o, INT_MAX);
  return 0;
}
int pthread_key_create(pthread_key_t *k, void (*destroy)(void *)) {
  for (int i = 0; i < KEYS; i++) if (!keys[i].used) { keys[i].used = 1; keys[i].destroy = destroy; *k = i; return 0; }
  return EAGAIN;
}
int pthread_key_delete(pthread_key_t k) { if (k >= KEYS || !keys[k].used) return EINVAL; keys[k].used = 0; keys[k].serial++; return 0; }
void *pthread_getspecific(pthread_key_t k) { return k < KEYS && me->values[k].serial == keys[k].serial ? me->values[k].value : NULL; }
int pthread_setspecific(pthread_key_t k, const void *v) { if (k >= KEYS || !keys[k].used) return EINVAL; me->values[k].value = (void *)v; me->values[k].serial = keys[k].serial; return 0; }

/* ---- Mutexes: type, owner, how often ---- */
#define TYPE(m) ((m)->__u.__i[0] & 3)
#define OWNER(m) (*(struct __pthread *volatile *)&(m)->__u.__i[1])
#define TIMES(m) ((m)->__u.__i[2])
static int lock(pthread_mutex_t *m, clockid_t clock, const struct timespec *until) {
  if (OWNER(m) == me && TYPE(m) == PTHREAD_MUTEX_RECURSIVE) { if (TIMES(m) == INT_MAX) return EAGAIN; TIMES(m)++; return 0; }
  if (OWNER(m) == me && TYPE(m) == PTHREAD_MUTEX_ERRORCHECK) return EDEADLK;
  while (OWNER(m)) { if (bad(until)) return EINVAL; if (ure_thread_wait(m, left(clock, until), 0) == LATE && OWNER(m)) return ETIMEDOUT; }
  OWNER(m) = me; TIMES(m) = 1;
  return 0;
}
int pthread_mutex_init(pthread_mutex_t *restrict m, const pthread_mutexattr_t *restrict a) { *m = (pthread_mutex_t){0}; if (a) m->__u.__i[0] = a->__attr & 3; return 0; }
int pthread_mutex_destroy(pthread_mutex_t *m) { return OWNER(m) ? EBUSY : 0; }
int pthread_mutex_lock(pthread_mutex_t *m) { return lock(m, 0, NULL); }
int pthread_mutex_timedlock(pthread_mutex_t *restrict m, const struct timespec *restrict until) { return lock(m, CLOCK_REALTIME, until); }
int pthread_mutex_trylock(pthread_mutex_t *m) { return OWNER(m) && !(OWNER(m) == me && TYPE(m) == PTHREAD_MUTEX_RECURSIVE) ? EBUSY : lock(m, 0, NULL); }
int pthread_mutex_unlock(pthread_mutex_t *m) {
  if (TYPE(m) != PTHREAD_MUTEX_NORMAL && OWNER(m) != me) return EPERM;
  if (--TIMES(m) > 0) return 0;
  TIMES(m) = 0; OWNER(m) = NULL;
  /* The moment without a lock is the chance of the others, which do not run at the same time. */
  if (ure_thread_wake(m, 1)) ure_thread_yield();
  return 0;
}

/* ---- Conditions: the clock ---- */
static int wait(pthread_cond_t *c, pthread_mutex_t *m, clockid_t clock, const struct timespec *until) {
  if (OWNER(m) != me) return EPERM;
  if (bad(until)) return EINVAL;
  int times = TIMES(m);
  /* The lock goes without a change of turn: until this thread waits for the condition, a signal for it would be lost. */
  TIMES(m) = 0; OWNER(m) = NULL; ure_thread_wake(m, 1);
  int r = ure_thread_wait(c, left(clock, until), 0);
  while (OWNER(m)) ure_thread_wait(m, -1, 0);
  OWNER(m) = me; TIMES(m) = times;
  return r == LATE ? ETIMEDOUT : 0;
}
int pthread_cond_init(pthread_cond_t *restrict c, const pthread_condattr_t *restrict a) { *c = (pthread_cond_t){0}; if (a) c->__u.__i[0] = a->__attr & 0x7fffffff; return 0; }
int pthread_condattr_setclock(pthread_condattr_t *a, clockid_t clock) { if (clock != CLOCK_REALTIME && clock != CLOCK_MONOTONIC) return EINVAL; a->__attr = clock == CLOCK_MONOTONIC; return 0; }
int pthread_condattr_getclock(const pthread_condattr_t *restrict a, clockid_t *restrict clock) { *clock = a->__attr & 1 ? CLOCK_MONOTONIC : CLOCK_REALTIME; return 0; }
/* The C library keeps the other getters in one file with the one above, so all of them are here, as musl stores the attributes. */
int pthread_condattr_getpshared(const pthread_condattr_t *restrict a, int *restrict shared) { *shared = a->__attr >> 31; return 0; }
int pthread_attr_getdetachstate(const pthread_attr_t *a, int *state) { *state = a->__u.__i[3]; return 0; }
int pthread_attr_getguardsize(const pthread_attr_t *restrict a, size_t *restrict size) { *size = a->__u.__s[1]; return 0; }
int pthread_attr_getschedparam(const pthread_attr_t *restrict a, struct sched_param *restrict p) { p->sched_priority = a->__u.__i[6]; return 0; }
int pthread_attr_getstack(const pthread_attr_t *restrict a, void **restrict at, size_t *restrict size) { if (!a->__u.__s[2]) return EINVAL; *size = a->__u.__s[0]; *at = (void *)(a->__u.__s[2] - *size); return 0; }
int pthread_attr_getstacksize(const pthread_attr_t *restrict a, size_t *restrict size) { *size = a->__u.__s[0]; return 0; }
int pthread_barrierattr_getpshared(const pthread_barrierattr_t *restrict a, int *restrict shared) { *shared = !!a->__attr; return 0; }
int pthread_mutexattr_getprotocol(const pthread_mutexattr_t *restrict a, int *restrict p) { *p = a->__attr / 8u % 2; return 0; }
int pthread_mutexattr_getpshared(const pthread_mutexattr_t *restrict a, int *restrict shared) { *shared = a->__attr / 128u % 2; return 0; }
int pthread_mutexattr_getrobust(const pthread_mutexattr_t *restrict a, int *restrict robust) { *robust = a->__attr / 4u % 2; return 0; }
int pthread_mutexattr_gettype(const pthread_mutexattr_t *restrict a, int *restrict type) { *type = a->__attr & 3; return 0; }
int pthread_rwlockattr_getpshared(const pthread_rwlockattr_t *restrict a, int *restrict shared) { *shared = a->__attr[0]; return 0; }
int pthread_cond_destroy(pthread_cond_t *c) { return 0; }
int pthread_cond_wait(pthread_cond_t *restrict c, pthread_mutex_t *restrict m) { return wait(c, m, 0, NULL); }
int pthread_cond_timedwait(pthread_cond_t *restrict c, pthread_mutex_t *restrict m, const struct timespec *restrict until) { return wait(c, m, c->__u.__i[0] & 1 ? CLOCK_MONOTONIC : CLOCK_REALTIME, until); }
int pthread_cond_signal(pthread_cond_t *c) { ure_thread_wake(c, 1); return 0; }
int pthread_cond_broadcast(pthread_cond_t *c) { ure_thread_wake(c, INT_MAX); return 0; }

/* ---- Locks for many readers: -1 for a writer, or how many read; how many writers wait ---- */
#define READERS(l) ((l)->__u.__i[0])
#define WRITERS(l) ((l)->__u.__i[1])
int pthread_rwlock_init(pthread_rwlock_t *restrict l, const pthread_rwlockattr_t *restrict a) { *l = (pthread_rwlock_t){0}; return 0; }
int pthread_rwlock_destroy(pthread_rwlock_t *l) { return 0; }
int pthread_rwlock_timedrdlock(pthread_rwlock_t *restrict l, const struct timespec *restrict until) {
  while (READERS(l) < 0) { if (bad(until)) return EINVAL; if (ure_thread_wait(l, left(CLOCK_REALTIME, until), 0) == LATE && READERS(l) < 0) return ETIMEDOUT; }
  READERS(l)++;
  return 0;
}
int pthread_rwlock_timedwrlock(pthread_rwlock_t *restrict l, const struct timespec *restrict until) {
  while (READERS(l)) { if (bad(until)) return EINVAL; if (ure_thread_wait(l, left(CLOCK_REALTIME, until), 0) == LATE && READERS(l)) return ETIMEDOUT; }
  READERS(l) = -1;
  return 0;
}
int pthread_rwlock_rdlock(pthread_rwlock_t *l) { return pthread_rwlock_timedrdlock(l, NULL); }
int pthread_rwlock_wrlock(pthread_rwlock_t *l) { return pthread_rwlock_timedwrlock(l, NULL); }
int pthread_rwlock_tryrdlock(pthread_rwlock_t *l) { return READERS(l) < 0 ? EBUSY : pthread_rwlock_rdlock(l); }
int pthread_rwlock_trywrlock(pthread_rwlock_t *l) { return READERS(l) ? EBUSY : pthread_rwlock_wrlock(l); }
int pthread_rwlock_unlock(pthread_rwlock_t *l) { if (READERS(l) < 0) READERS(l) = 0; else READERS(l)--; if (!READERS(l)) ure_thread_wake(l, INT_MAX); return 0; }

/* ---- Barriers: how many, how many are here, which round ---- */
int pthread_barrier_init(pthread_barrier_t *restrict b, const pthread_barrierattr_t *restrict a, unsigned n) { if (!n || n > INT_MAX) return EINVAL; *b = (pthread_barrier_t){0}; b->__u.__i[0] = n; return 0; }
int pthread_barrier_destroy(pthread_barrier_t *b) { return 0; }
int pthread_barrier_wait(pthread_barrier_t *b) {
  volatile int *v = b->__u.__vi; int round = v[2];
  if (++v[1] == v[0]) { v[1] = 0; v[2]++; ure_thread_wake(b, INT_MAX); return PTHREAD_BARRIER_SERIAL_THREAD; }
  while (v[2] == round) ure_thread_wait(b, -1, 0);
  return 0;
}
int pthread_spin_lock(pthread_spinlock_t *s) { while (*(volatile int *)s) ure_thread_yield(); *s = 1; return 0; }
int pthread_spin_trylock(pthread_spinlock_t *s) { if (*s) return EBUSY; *s = 1; return 0; }
int pthread_spin_unlock(pthread_spinlock_t *s) { *s = 0; return 0; }

/* ---- Semaphores ---- */
int sem_init(sem_t *s, int shared, unsigned n) { if (n > INT_MAX) { errno = EINVAL; return -1; } *s = (sem_t){0}; s->__val[0] = n; return 0; }
int sem_destroy(sem_t *s) { return 0; }
int sem_getvalue(sem_t *restrict s, int *restrict n) { *n = s->__val[0]; return 0; }
int sem_post(sem_t *s) { if (s->__val[0] == INT_MAX) { errno = EOVERFLOW; return -1; } s->__val[0]++; ure_thread_wake(s, 1); return 0; }
int sem_trywait(sem_t *s) { if (s->__val[0] > 0) { s->__val[0]--; return 0; } errno = EAGAIN; return -1; }
static int down(sem_t *s, clockid_t clock, const struct timespec *until) {
  while (s->__val[0] <= 0) {
    if (bad(until)) { errno = EINVAL; return -1; }
    int r = ure_thread_wait(s, left(clock, until), 1);
    if (r != WOKEN && s->__val[0] <= 0) { errno = r == LATE ? ETIMEDOUT : EINTR; return -1; }
  }
  s->__val[0]--;
  return 0;
}
int sem_wait(sem_t *s) { return down(s, 0, NULL); }
int sem_timedwait(sem_t *restrict s, const struct timespec *restrict until) { return down(s, CLOCK_REALTIME, until); }
int sem_clockwait(sem_t *restrict s, clockid_t clock, const struct timespec *restrict until) { return down(s, clock, until); }

/* ---- C11: the same under other names ---- */
static int c11(int e) { return e == 0 ? thrd_success : e == EBUSY ? thrd_busy : e == ETIMEDOUT ? thrd_timedout : e == ENOMEM || e == EAGAIN ? thrd_nomem : thrd_error; }
int thrd_create(thrd_t *t, thrd_start_t f, void *arg) { return c11(pthread_create(t, NULL, (void *(*)(void *))f, arg)); }
_Noreturn void thrd_exit(int n) { pthread_exit((void *)(intptr_t)n); }
int thrd_join(thrd_t t, int *n) { void *r; int e = pthread_join(t, &r); if (!e && n) *n = (intptr_t)r; return c11(e); }
int thrd_detach(thrd_t t) { return c11(pthread_detach(t)); }
thrd_t thrd_current(void) { return me; }
int (thrd_equal)(thrd_t a, thrd_t b) { return a == b; }
void thrd_yield(void) { ure_thread_yield(); }
int thrd_sleep(const struct timespec *t, struct timespec *rest) { int e = clock_nanosleep(CLOCK_REALTIME, 0, t, rest); return !e ? 0 : e == EINTR ? -1 : -2; }
void call_once(once_flag *o, void (*f)(void)) { pthread_once(o, f); }
int mtx_init(mtx_t *m, int type) { pthread_mutexattr_t a = {type & mtx_recursive ? PTHREAD_MUTEX_RECURSIVE : 0}; return c11(pthread_mutex_init((void *)m, &a)); }
void mtx_destroy(mtx_t *m) {}
int mtx_lock(mtx_t *m) { return c11(pthread_mutex_lock((void *)m)); }
int mtx_trylock(mtx_t *m) { return c11(pthread_mutex_trylock((void *)m)); }
int mtx_timedlock(mtx_t *restrict m, const struct timespec *restrict t) { return c11(pthread_mutex_timedlock((void *)m, t)); }
int mtx_unlock(mtx_t *m) { return c11(pthread_mutex_unlock((void *)m)); }
int cnd_init(cnd_t *c) { return c11(pthread_cond_init((void *)c, NULL)); }
void cnd_destroy(cnd_t *c) {}
int cnd_signal(cnd_t *c) { return c11(pthread_cond_signal((void *)c)); }
int cnd_broadcast(cnd_t *c) { return c11(pthread_cond_broadcast((void *)c)); }
int cnd_wait(cnd_t *c, mtx_t *m) { return c11(pthread_cond_wait((void *)c, (void *)m)); }
int cnd_timedwait(cnd_t *restrict c, mtx_t *restrict m, const struct timespec *restrict t) { return c11(pthread_cond_timedwait((void *)c, (void *)m, t)); }
int tss_create(tss_t *k, tss_dtor_t d) { return c11(pthread_key_create(k, d)); }
void tss_delete(tss_t k) { pthread_key_delete(k); }
int tss_set(tss_t k, void *v) { return c11(pthread_setspecific(k, v)); }
void *tss_get(tss_t k) { return pthread_getspecific(k); }

/* ---- Streams: one thread at a time, which may take one again ---- */
/* Each stream has a lock of its own, found by its address. Locks are never given back: a stream that comes after a closed one at
   the same address takes its lock, which was free when that closed. */
static struct stream_lock { FILE *f; pthread_mutex_t m; } stream_locks[256];
static pthread_mutex_t *stream_lock(FILE *f) {
  struct stream_lock *free_one = NULL;
  for (size_t i = (uintptr_t)f / 16 % 256, n = 0; n < 256; n++, i = (i + 1) % 256) {
    if (stream_locks[i].f == f) return &stream_locks[i].m;
    if (!stream_locks[i].f) { free_one = &stream_locks[i]; break; }
  }
  /* Past 256 streams, the others share one lock, which is slower for them but just as safe. */
  static struct stream_lock shared;
  if (!free_one) { if (shared.f) return &shared.m; free_one = &shared; }
  pthread_mutexattr_t a;
  pthread_mutexattr_init(&a); pthread_mutexattr_settype(&a, PTHREAD_MUTEX_RECURSIVE);
  free_one->f = f; pthread_mutex_init(&free_one->m, &a);
  return &free_one->m;
}
void flockfile(FILE *f) { pthread_mutex_lock(stream_lock(f)); }
int ftrylockfile(FILE *f) { return pthread_mutex_trylock(stream_lock(f)) ? -1 : 0; }
void funlockfile(FILE *f) { pthread_mutex_unlock(stream_lock(f)); }
