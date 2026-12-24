#include "pthread_impl.h"
/* What each thread has of its own about signals. The first thread is in the list only once there are others. */
struct __ure_thread {
	unsigned blocked[2];
	/* Signals that this thread will handle, and those of them that were sent to it and not to the process. */
	unsigned held[2], directed[2];
	/* What it waits for in sigtimedwait. */
	unsigned waits[2];
	/* How many handlers have run on it, and whether the call that the last ones interrupted goes on. */
	unsigned ran; int restart;
	/* It is in a call where pthread_cancel may end it. */
	int cancellable;
	/* sigaltstack */
	char *alt; unsigned alt_size;
	pthread_t of; struct __ure_thread *next;
/* It only waits for another that goes on in its place (ure_signals_follow). */ int aside; };
extern hidden _Thread_local struct __ure_thread __ure_mine;
hidden void __ure_thread_added(pthread_t);
hidden void __ure_thread_gone(void);
/* Only programs that load libraries have it (src/ldso/dlopen.c). */
weak hidden void __ure_libraries_end(void);
/* Lets a thread that waits go on, to handle a signal. Only programs that make threads have it. */
weak hidden void __ure_interrupt(pthread_t);
hidden long __ure_tkill(int tid, int n);
hidden long __ure_signal_self(int n);
hidden long __ure_sigpending(unsigned *, unsigned long);
hidden long __ure_sigtimedwait(const unsigned *, void *, const void *, unsigned long);
hidden long __ure_masked(const unsigned *mask, long n, long a, long b, long c, long d, long e, long f);
hidden long __ure_sigaltstack(const void *, void *);
hidden int __ure_run_handlers(void);
/* A system call of the process, or of the child that this thread speaks for. */
hidden long __ure_ask(long n, long a, long b, long c, long d, long e, long f);
hidden int __ure_is_child(void);
hidden void __ure_signals_child(void);
