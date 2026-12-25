/* Every system call of the C library, and of programs that use syscall(), comes through here. What is about this process's own memory,
   threads and signal handlers is answered here, as a fork copies it and an exec forgets it; everything else URE answers. */
#include <errno.h>
#include <limits.h>
#include <sched.h>
#include "futex.h"
#include "pthread_impl.h"
#include "syscall.h"
#include "borrow.h"
#include "ure_threads.h"
#include "ure.h"
#define FROM_URE(m, n) __attribute__((__import_module__(m), __import_name__(n)))
FROM_URE("linux", "syscall") long __ure_import_call_ure(long, long, long, long, long, long, long);
FROM_URE("ure_v0", "thread_wait") int __ure_import_wait_thread(int *at, double ms, int signals);
FROM_URE("ure_v0", "thread_wake") int __ure_import_wake_thread(int *at, int n);
FROM_URE("ure_v0", "thread_yield") void __ure_import_yield_thread(void);
FROM_URE("ure_v0", "thread_ms") double __ure_import_computed_ms(void *thread);
/* Set by URE when a thread has had its turn for long. At the end of its system call the others have theirs, as a kernel's scheduler does it:
   they may only sleep, or want a lock that it always takes again at once. */
static volatile int hurry;
__attribute__((__export_name__("ure_thread_hurry"))) void __ure_thread_hurry(void) { hurry = 1; }

static long wait_until(int *at, int value, double ms)
{
	if (*at != value) return -EAGAIN;
	int r = __ure_import_wait_thread(at, ms, 1);
	return r == 1 ? -ETIMEDOUT : r == 2 ? -EINTR : 0;
}
static double left(const long long *t, int op)
{
	if (!t) return -1;
	double ms = t[0] * 1e3 + (int)t[1] / 1e6;
	if ((op & 127) == FUTEX_WAIT) return ms;
	long long now[2];
	__ure_import_call_ure(SYS_clock_gettime64, op & FUTEX_CLOCK_REALTIME ? CLOCK_REALTIME : CLOCK_MONOTONIC, (long)now, 0, 0, 0, 0);
	ms -= now[0] * 1e3 + (int)now[1] / 1e6;
	return ms > 0 ? ms : 0;
}
static long futex(int *at, int op, int value, const long long *time, int *other, int bits)
{
	switch (op & 127) {
	case FUTEX_WAIT: return wait_until(at, value, left(time, op));
	case 9: return bits ? wait_until(at, value, left(time, op)) : -EINVAL;
	case FUTEX_WAKE: case 10: if (__ure_import_wake_thread(at, value)) hurry = 1; return 0;
	/* Those moved to the other address wake up here instead, which programs must allow for anyway. */
	case FUTEX_REQUEUE: case FUTEX_CMP_REQUEUE: return (op & 127) == FUTEX_CMP_REQUEUE && *at != bits ? -EAGAIN : __ure_import_wake_thread(at, INT_MAX);
	/* Locks that lend the waiting thread's priority to the owner. All threads here have the same. The kernel's part is to know the owner. */
	case 6: case 13: case 8: for (int waited = 0, me = __pthread_self()->tid;;) {
		int v = *at, owner = v & 0x3fffffff;
		if (!owner) { *at = me | (v & 0x40000000) | (waited ? 0x80000000 : 0); return 0; }
		if (owner == me) return -EDEADLK;
		if ((op & 127) == 8) return -EAGAIN;
		*at = v | 0x80000000; waited = 1;
		if (wait_until(at, *at, left(time, op | ((op & 127) == 6 ? FUTEX_CLOCK_REALTIME : 0))) == -ETIMEDOUT) return -ETIMEDOUT;
	}
	case 7: if ((*at & 0x3fffffff) != __pthread_self()->tid) return -EPERM; *at = 0; __ure_import_wake_thread(at, 1); return 0;
	}
	return -ENOSYS;
}
/* What a thread or, with all its threads, the process computed. 0: ask the kernel. */
static int computed(int clock, long long *to)
{
	pthread_t self = __pthread_self(), t = self;
	int number = ~(clock >> 3), one = clock == CLOCK_THREAD_CPUTIME_ID || (clock < 0 && (clock & 7) == 6);
	if (!one && clock != CLOCK_PROCESS_CPUTIME_ID && !(clock < 0 && (clock & 7) == 2 && (!number || number == __ure_import_call_ure(SYS_getpid, 0, 0, 0, 0, 0, 0)))) return 0;
	if (one && clock < 0 && number) { while (t->tid != number) if ((t = t->next) == self) return -EINVAL; }
	double ms = __ure_import_computed_ms(one ? t : 0);
	if (ms < 0) return 0;
	to[0] = ms / 1e3; to[1] = (ms - to[0] * 1e3) * 1e6;
	return 1;
}
weak hidden _Noreturn void __ure_borrow_end(struct __ure_borrow *);
/* What a child in this memory asks. When it has ended or another program runs in its place, its parent goes on. */
static long as_child(struct __ure_borrow *child, long n, long a, long b, long c, long d, long e, long f)
{
	long r = __ure_import_call_ure(n == SYS_exit ? SYS_exit_group : n, a, b, c, d, e, f);
	if (n == SYS_exit || n == SYS_exit_group || (n == SYS_execve && !r) || (r < 0 && __ure_import_call_ure(SYS_getpid, 0, 0, 0, 0, 0, 0) == -ESRCH)) __ure_borrow_end(child);
	return r;
}
hidden int __ure_is_child(void) { return __ure_borrow_end && __pthread_self()->sysinfo; }
hidden long __ure_ask(long n, long a, long b, long c, long d, long e, long f)
{
	struct __ure_borrow *child = __ure_borrow_end ? (void *)__pthread_self()->sysinfo : 0;
	return child ? as_child(child, n, a, b, c, d, e, f) : __ure_import_call_ure(n, a, b, c, d, e, f);
}
static long answer(long n, long a, long b, long c, long d, long e, long f)
{
	if (n == SYS_exit || n == SYS_exit_group) if (__ure_is_child()) return __ure_ask(n, a, 0, 0, 0, 0, 0);
	switch (n) {
	case SYS_mmap2: return __ure_mmap((char *)a, b, c, d, e, (long long)(unsigned long)f * 4096);
	case SYS_munmap: return __ure_munmap((char *)a, b);
	case SYS_mremap: return __ure_mremap((char *)a, b, c, d, (char *)e);
	case SYS_msync: return __ure_msync((char *)a, b);
	/* WebAssembly has no page protection, and the browser decides about paging: programs may ask, and nothing changes. */
	case SYS_mprotect: return a & 4095 ? -EINVAL : 0;
	case SYS_madvise: return a & 4095 ? -EINVAL : 0;
	/* All of it is in memory. */
	case SYS_mincore: if (a & 4095) return -EINVAL; for (unsigned long i = 0; i < ((unsigned long)b + 4095) / 4096; i++) ((char *)c)[i] = 1; return 0;
	/* There is no room behind the data to grow into, so the C library takes its memory from mmap. */
	case SYS_brk: return 0;
	case SYS_futex_time64: return futex((int *)a, b, c, (void *)d, (int *)e, f);
	case SYS_clock_gettime64: { int r = (a == CLOCK_PROCESS_CPUTIME_ID || a == CLOCK_THREAD_CPUTIME_ID || a < 0) && b && !__ure_is_child() ? computed(a, (void *)b) : 0; if (r) return r < 0 ? r : 0; break; }
	case SYS_sched_yield: __ure_import_yield_thread(); return 0;
	/* The browser does not tell. */
	case SYS_getcpu: if (a) *(unsigned *)a = 0; if (b) *(unsigned *)b = 0; return 0;
	/* URE's kernel only knows processes. */
	case SYS_gettid: return __pthread_self()->tid;
	/* The first thread's end is the process's. Others are linked in only where threads are made. */
	case SYS_exit: if (__ure_end_thread && !__pthread_self()->tid) __ure_end_thread(); __ure_memory_end(); break;
	case SYS_exit_group: __ure_memory_end(); break;
	case SYS_rt_sigaction: return d == _NSIG / 8 ? __ure_sigaction(a, (void *)b, (void *)c) : -EINVAL;
	case SYS_rt_sigprocmask: return d == _NSIG / 8 ? __ure_sigprocmask(a, (void *)b, (void *)c) : -EINVAL;
	case SYS_rt_sigsuspend: return __ure_sigsuspend((void *)a);
	case SYS_sigaltstack: return __ure_sigaltstack((void *)a, (void *)b);
	case SYS_getitimer: return __ure_itimer(a, 0, (void *)b);
	case SYS_setitimer: return __ure_itimer(a, (void *)b, (void *)c);
	case SYS_rt_sigpending: return __ure_sigpending((void *)a, b);
	case SYS_rt_sigtimedwait_time64: return d == _NSIG / 8 ? __ure_sigtimedwait((void *)a, (void *)b, (void *)c, d) : -EINVAL;
	case SYS_tkill: return __ure_tkill(a, b);
	case SYS_tgkill: return a == __ure_ask(SYS_getpid, 0, 0, 0, 0, 0, 0) ? __ure_tkill(b, c) : -ESRCH;
	/* URE's kernel has the first 31 signals. The others reach only the process itself. */
	case SYS_kill: if (b > 31 && b < _NSIG) return a == __ure_ask(SYS_getpid, 0, 0, 0, 0, 0, 0) ? __ure_signal_self(b) : -EINVAL; break;
	case SYS_ppoll_time64: if (d) return __ure_masked((void *)d, n, a, b, c, 0, 0, 0); break;
	case SYS_pselect6_time64: if (f && *(long *)f) return __ure_masked(*(void **)f, n, a, b, c, d, e, 0); break;
	case SYS_epoll_pwait: if (e) return __ure_masked((void *)e, n, a, b, c, d, 0, 0); break;
	/* What a mutex needs when its owner ends is done by pthread_exit, and nobody else sees this memory. */
	case SYS_set_robust_list: return 0;
	case SYS_get_robust_list: *(long *)b = 0; *(long *)c = 3 * sizeof(long); return 0;
	}
	return __ure_ask(n, a, b, c, d, e, f);
}
hidden long __ure_syscall(long n, long a, long b, long c, long d, long e, long f)
{
	struct __ure_thread *t = &__ure_mine;
	unsigned ran = t->ran;
	long r = answer(n, a, b, c, d, e, f);
	if (hurry) { hurry = 0; __ure_import_yield_thread(); }
	if (((t->held[0] & ~t->blocked[0]) | (t->held[1] & ~t->blocked[1])) && !__ure_is_child()) __ure_run_handlers();
	/* The C library looks again at what it waits for. It hears of a signal only if that has to end the wait. */
	if (r == -EINTR && n == SYS_futex_time64 && (ran == t->ran || t->restart)) r = 0;
	return r;
}
