#include "ure_threads.h"
#include "syscall.h"
hidden long __cancel(void);
hidden const char __cp_begin[1], __cp_end[1], __cp_cancel[1];
/* Nothing interrupts a thread between this check and the call. The signal of pthread_cancel interrupts a call that waits, which then
   returns EINTR (src/ure/signal.c). */
long __syscall_cp_asm(volatile void *cancel, long n, long a, long b, long c, long d, long e, long f)
{
	if (*(volatile int *)cancel) return __cancel();
	__ure_mine.cancellable = 1;
	long r = __ure_syscall(n, a, b, c, d, e, f);
	__ure_mine.cancellable = 0;
	return r;
}
