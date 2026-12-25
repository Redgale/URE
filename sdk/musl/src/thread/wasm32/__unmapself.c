/* Threads take turns: one runs until it has to wait, and URE then lets the next one go on. */
#include "pthread_impl.h"
#include "syscall.h"
#include "ure_threads.h"
#define FROM_URE(n) __attribute__((__import_module__("ure_v0"), __import_name__(n)))
FROM_URE("thread_start") int __ure_import_start_thread(void *stack, void *thread);
FROM_URE("thread_exit") _Noreturn void __ure_import_exit_thread(void);
FROM_URE("thread_interrupt") void __ure_import_interrupt_thread(void *thread);

struct begin { int (*f)(void *); void *arg; int *clear; };

/* The signature of musl's own, which is written for each processor. */
int __ure_clone_thread(int (*f)(void *), void *stack, int flags, void *arg, int *tid, void *tp, int *clear)
{
	struct begin *b = (void *)(((uintptr_t)stack & -16) - 32);
	*b = (struct begin){ f, arg, clear };
	int n = __ure_syscall(SYS_clone, flags, 0, 0, 0, 0, 0);
	if (n < 0) return n;
	*tid = n;
	((pthread_t)tp)->sysinfo = (uintptr_t)b;
	if (__ure_import_start_thread(b, tp) < 0) return -EAGAIN;
	__ure_thread_added(tp);
	return n;
}
__attribute__((__export_name__("ure_thread_run"))) void __ure_thread_run(pthread_t t)
{
	struct begin *b = (void *)t->sysinfo;
	/* From now on this is where a child would be (src/ure/borrow.c). */
	t->sysinfo = 0;
	b->f(b->arg);
}
/* Returns where the variables of the thread are whose turn it is; 0 is the first thread. */
static pthread_t first;
hidden void __ure_first_thread(pthread_t t) { first = t; }
__attribute__((__export_name__("ure_thread_enter"))) void *__ure_thread_enter(pthread_t t)
{
	if (!first) first = __pthread_self();
	if (!t) t = first;
	__ure_tp = (uintptr_t)t;
	return t->dtv;
}
hidden void __ure_interrupt(pthread_t t) { __ure_import_interrupt_thread(t == first ? 0 : t); }
/* The end of a thread: whoever waits for the list of threads may go on. */
hidden _Noreturn void __ure_end_thread(void)
{
	__ure_thread_gone();
	__thread_list_lock = 0;
	__wake(&__thread_list_lock, 1, 1);
	__ure_import_exit_thread();
}
/* The stack of a thread that ends is not used again: nothing more is called on it but the import that ends it. This is here, with
   the rest, because pthread_create.c refers to it, which is how the linker finds this file. */
void __unmapself(void *base, size_t size) { __ure_thread_gone(); __syscall(SYS_munmap, base, size); __ure_end_thread(); }
