#define _GNU_SOURCE
#include <errno.h>
#include <sched.h>
#include <stdarg.h>
#include "pthread_impl.h"
/* Only a program that makes threads has this one: it is linked with pthread_create. */
weak hidden int __ure_clone_thread(int (*)(void *), void *, int, void *, int *, void *, int *);
hidden int __ure_clone_borrowing(int (*)(void *), void *, int, void *);
int __clone(int (*f)(void *), void *stack, int flags, void *arg, ...)
{
	if (flags & CLONE_THREAD) {
		va_list a;
		va_start(a, arg);
		int *tid = va_arg(a, int *);
		void *tp = va_arg(a, void *);
		int *clear = va_arg(a, int *);
		va_end(a);
		return __ure_clone_thread(f, stack, flags, arg, tid, tp, clear);
	}
	if ((flags & (CLONE_VM | CLONE_VFORK)) == (CLONE_VM | CLONE_VFORK)) return __ure_clone_borrowing(f, stack, flags, arg);
	return -EINVAL;
}
