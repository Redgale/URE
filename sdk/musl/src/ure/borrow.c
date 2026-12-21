/* A child that borrows its parent's memory until it starts another program or ends (vfork, posix_spawn). Its function runs right
   here, while URE takes every system call as the child's. What ends the child leaves this function by throwing. */
#include "pthread_impl.h"
#include "syscall.h"
#define FROM_URE(n) __attribute__((__import_module__("linux"), __import_name__(n)))
FROM_URE("borrow") int borrow(int (*)(void *), void *);
hidden int __ure_clone_borrowing(int (*f)(void *), void *stack, int flags, void *arg)
{
	pthread_t self = __pthread_self();
	int tid = self->tid, r = borrow(f, arg);
	self->tid = tid;
	return r;
}
__attribute__((__export_name__("ure_borrow_run"))) int __ure_borrow_run(int (*f)(void *), void *arg) { return f(arg); }
