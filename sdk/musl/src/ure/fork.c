/* A fork whose child goes on beside its parent, from the same place. Only a program that is prepared for it can do this: Binaryen's
   Asyncify lets it leave its functions and enter them again (`xtask linux-cc-forks`, ADR 0047). Such a program links with
   -Wl,-u,__ure_true_fork; in others the child borrows the memory (borrow.c). */
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include "libc.h"
#include "lock.h"
#include "pthread_impl.h"
#include "fork_impl.h"
#include "ure_threads.h"
/* Takes the free end of the stack, where the calls are noted. Returns 0 in the child. */
__attribute__((__import_module__("ure_v0"), __import_name__("fork"))) int ure_fork(uintptr_t);

/* As musl's fork: the child has only the thread that called, so nobody else may be in the middle of something of the C library's. */
static volatile int *const no_lock = 0;
weak_alias(no_lock, __at_quick_exit_lockptr);
weak_alias(no_lock, __atexit_lockptr);
weak_alias(no_lock, __gettext_lockptr);
weak_alias(no_lock, __locale_lockptr);
weak_alias(no_lock, __random_lockptr);
weak_alias(no_lock, __sem_open_lockptr);
weak_alias(no_lock, __stdio_ofl_lockptr);
weak_alias(no_lock, __syslog_lockptr);
weak_alias(no_lock, __timezone_lockptr);
weak_alias(no_lock, __bump_lockptr);
weak_alias(no_lock, __vmlock_lockptr);
static volatile int *const *const locks[] = {
	&__at_quick_exit_lockptr, &__atexit_lockptr, &__gettext_lockptr, &__locale_lockptr, &__random_lockptr,
	&__sem_open_lockptr, &__stdio_ofl_lockptr, &__syslog_lockptr, &__timezone_lockptr, &__bump_lockptr,
};
#define EACH_LOCK(l) for (int i = 0; i < sizeof locks / sizeof *locks; i++) for (volatile int *l = *locks[i]; l; l = 0)
static void nothing(int x) { }
weak_alias(nothing, __malloc_atfork);
weak_alias(nothing, __aio_atfork);
weak_alias(nothing, __pthread_key_atfork);
static void none(void) { }
weak_alias(none, __tl_lock);
weak_alias(none, __tl_unlock);
weak hidden void __ure_first_thread(pthread_t);

hidden int __ure_true_fork(void)
{
	extern hidden unsigned char __stack_low;
	pthread_t self = __pthread_self(), next = self->next;
	int threads = libc.need_locks > 0;
	sigset_t set;
	__block_app_sigs(&set);
	if (threads) {
		__pthread_key_atfork(-1);
		__aio_atfork(-1);
		__inhibit_ptc();
		EACH_LOCK(l) LOCK(l);
		__malloc_atfork(-1);
		__tl_lock();
	}
	int r = ure_fork(((uintptr_t)&__stack_low + 31) & ~(uintptr_t)15);
	if (!r) {
		if (threads) for (pthread_t t = next; t != self; t = t->next) t->tid = -1;
		self->tid = __syscall(SYS_getpid);
		self->robust_list.off = 0;
		self->robust_list.pending = 0;
		self->next = self->prev = self;
		__thread_list_lock = 0;
		libc.threads_minus_1 = 0;
		if (libc.need_locks) libc.need_locks = -1;
		if (__ure_first_thread) __ure_first_thread(self);
		__aio_atfork(1);
		if (threads && __vmlock_lockptr) __vmlock_lockptr[0] = __vmlock_lockptr[1] = 0;
	}
	if (threads) {
		__tl_unlock();
		__malloc_atfork(!r);
		EACH_LOCK(l) if (r) UNLOCK(l); else *l = 0;
		__release_ptc();
		if (r) __aio_atfork(0);
		__pthread_key_atfork(!r);
	}
	__restore_sigs(&set);
	return r;
}
