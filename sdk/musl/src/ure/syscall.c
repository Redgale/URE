/* Every system call of the C library, and of programs that use syscall(), comes through here. What is about this process's own memory,
   threads and signal handlers is answered here, as a fork copies it and an exec forgets it; everything else URE answers. */
#include <errno.h>
#include <limits.h>
#include <sched.h>
#include "futex.h"
#include "pthread_impl.h"
#include "syscall.h"
#include "borrow.h"
#include "ure.h"
#define FROM_URE(m, n) __attribute__((__import_module__(m), __import_name__(n)))
FROM_URE("linux", "syscall") long call_ure(long, long, long, long, long, long, long);
FROM_URE("ure_v0", "thread_wait") int wait_thread(int *at, double ms, int signals);
FROM_URE("ure_v0", "thread_wake") int wake_thread(int *at, int n);
FROM_URE("ure_v0", "thread_yield") void yield_thread(void);
/* Set by URE when a thread has had its turn for long. */
static volatile int hurry;
__attribute__((__export_name__("ure_thread_hurry"))) void __ure_thread_hurry(void) { hurry = 1; }

static long wait_until(int *at, int value, double ms)
{
	if (*at != value) return -EAGAIN;
	int r = wait_thread(at, ms, 1);
	return r == 1 ? -ETIMEDOUT : r == 2 ? -EINTR : 0;
}
static double left(const long long *t, int op)
{
	if (!t) return -1;
	double ms = t[0] * 1e3 + (int)t[1] / 1e6;
	if ((op & 127) == FUTEX_WAIT) return ms;
	long long now[2];
	call_ure(SYS_clock_gettime64, op & FUTEX_CLOCK_REALTIME ? CLOCK_REALTIME : CLOCK_MONOTONIC, (long)now, 0, 0, 0, 0);
	ms -= now[0] * 1e3 + (int)now[1] / 1e6;
	return ms > 0 ? ms : 0;
}
static long futex(int *at, int op, int value, const long long *time, int *other, int bits)
{
	switch (op & 127) {
	case FUTEX_WAIT: return wait_until(at, value, left(time, op));
	case 9: return bits ? wait_until(at, value, left(time, op)) : -EINVAL;
	case FUTEX_WAKE: case 10: { int n = wake_thread(at, value); if (hurry) { hurry = 0; yield_thread(); } return n; }
	/* Those moved to the other address wake up here instead, which programs must allow for anyway. */
	case FUTEX_REQUEUE: case FUTEX_CMP_REQUEUE: return (op & 127) == FUTEX_CMP_REQUEUE && *at != bits ? -EAGAIN : wake_thread(at, INT_MAX);
	}
	return -ENOSYS;
}
weak hidden _Noreturn void __ure_borrow_end(struct __ure_borrow *);
/* What a child in this memory asks. When it has ended or another program runs in its place, its parent goes on. */
static long as_child(struct __ure_borrow *child, long n, long a, long b, long c, long d, long e, long f)
{
	long r = call_ure(n == SYS_exit ? SYS_exit_group : n, a, b, c, d, e, f);
	if (n == SYS_exit || n == SYS_exit_group || (n == SYS_execve && !r) || (r < 0 && call_ure(SYS_getpid, 0, 0, 0, 0, 0, 0) == -ESRCH)) __ure_borrow_end(child);
	return r;
}
static long ask(long n, long a, long b, long c, long d, long e, long f)
{
	struct __ure_borrow *child = __ure_borrow_end ? (void *)__pthread_self()->sysinfo : 0;
	return child ? as_child(child, n, a, b, c, d, e, f) : call_ure(n, a, b, c, d, e, f);
}
hidden long __ure_syscall(long n, long a, long b, long c, long d, long e, long f)
{
	if (n == SYS_exit || n == SYS_exit_group) if (__ure_borrow_end && __pthread_self()->sysinfo) return ask(n, a, 0, 0, 0, 0, 0);
	switch (n) {
	case SYS_mmap2: return __ure_mmap((char *)a, b, c, d, e, (long long)(unsigned long)f * 4096);
	case SYS_munmap: return __ure_munmap((char *)a, b);
	case SYS_mremap: return __ure_mremap((char *)a, b, c, d, (char *)e);
	case SYS_msync: return __ure_msync((char *)a, b);
	/* WebAssembly has no page protection, and the browser decides about paging: programs may ask, and nothing changes. */
	case SYS_mprotect: return a & 4095 ? -EINVAL : 0;
	case SYS_madvise: return a & 4095 ? -EINVAL : 0;
	/* There is no room behind the data to grow into, so the C library takes its memory from mmap. */
	case SYS_brk: return 0;
	case SYS_futex_time64: return futex((int *)a, b, c, (void *)d, (int *)e, f);
	case SYS_sched_yield: yield_thread(); return 0;
	/* The first thread's end is the process's. Others are linked in only where threads are made. */
	case SYS_exit: if (__ure_end_thread && !__pthread_self()->tid) __ure_end_thread(); __ure_memory_end(); break;
	case SYS_exit_group: __ure_memory_end(); break;
	case SYS_rt_sigaction: return d == _NSIG / 8 ? __ure_sigaction(a, (void *)b, (void *)c) : -EINVAL;
	case SYS_rt_sigprocmask: return d == _NSIG / 8 ? __ure_sigprocmask(a, (void *)b, (void *)c) : -EINVAL;
	case SYS_rt_sigsuspend: return __ure_sigsuspend((void *)a);
	case SYS_getitimer: return __ure_itimer(a, 0, (void *)b);
	case SYS_setitimer: return __ure_itimer(a, (void *)b, (void *)c);
	/* A signal for a thread goes to the process, of which one thread runs at a time. */
	case SYS_tkill: return ask(SYS_kill, ask(SYS_getpid, 0, 0, 0, 0, 0, 0), b, 0, 0, 0, 0);
	case SYS_tgkill: return ask(SYS_kill, a, c, 0, 0, 0, 0);
	}
	return ask(n, a, b, c, d, e, f);
}
