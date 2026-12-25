#include <errno.h>
#include <stdlib.h>
#include "libc.h"
#include "pthread_impl.h"
#include "syscall.h"
#include "borrow.h"
extern char **__environ;
#include "ure_threads.h"
/* Begins or ends such a child; with BORROW_COPIED, the end brings the memory back as it was. Returns the child. */
__attribute__((__import_module__("linux"), __import_name__("borrow"))) int __ure_import_borrow(int);

/* The field is free: musl keeps the kernel's entry point there on processors that have one. */
#define INNERMOST(self) (*(struct __ure_borrow **)&(self)->sysinfo)
hidden int __ure_borrow_begin(struct __ure_borrow *b, int kind)
{
	pthread_t self = __pthread_self();
	b->outer = INNERMOST(self);
	b->environment = __environ;
	__ure_signals_save(&b->signals);
	INNERMOST(self) = b;
	int r = __ure_import_borrow(kind);
	if (r < 0) INNERMOST(self) = b->outer, __ure_signals_restore(&b->signals); else __ure_signals_child();
	return r;
}
static struct __ure_borrow *ended;
hidden _Noreturn void __ure_borrow_end(struct __ure_borrow *b)
{
	int child = __ure_import_borrow(BORROW_END);
	b->child = child;
	INNERMOST(__pthread_self()) = b->outer;
	__ure_signals_restore(&b->signals);
	ended = b;
	longjmp(b->env, 1);
}
/* For posix_spawn, system and popen. */
hidden int __ure_clone_borrowing(int (*f)(void *), void *stack, int flags, void *arg)
{
	struct __ure_borrow b;
	if (setjmp(b.env)) return b.child;
	int r = __ure_borrow_begin(&b, BORROW_SHARED);
	if (r < 0) return r;
	__syscall(SYS_exit, f(arg));
	for (;;) __syscall(SYS_exit_group, 127);
}

/* vfork() and fork() are macros (unistd.h), because the point to come back to must be in the function that calls them. Threads take
   turns only at system calls, so nothing comes between these steps. */
static struct __ure_borrow *next;
void *__ure_child_env(void)
{
	static struct __ure_borrow failed;
	next = malloc(sizeof *next);
	return (next ? next : &failed)->env;
}
static pid_t begin(int kind)
{
	struct __ure_borrow *b = next;
	next = 0;
	if (!b) { errno = ENOMEM; return -1; }
	int r = __ure_borrow_begin(b, kind);
	if (r >= 0) return 0;
	free(b);
	return __syscall_ret(r);
}
static pid_t back(void)
{
	pid_t child = ended->child;
	free(ended);
	return child;
}
pid_t __ure_vfork(int again) { return again ? back() : begin(BORROW_SHARED); }

/* The child is a process of its own that goes on from the same place, if URE can leave and enter all functions that are open: not those of
   libraries, not in signal handlers, not while one holds a caught exception (fork.c). Otherwise it borrows the memory:
   the child runs first, until it starts a program or ends; what it writes to memory is then undone. A child that waits for its
   parent would wait for ever, and one that returns from the function that called fork has nowhere to come back to: a program that
   needs either must be built for a real fork (fork.c), which it then gets here. Other threads would lose what they do meanwhile, so with them only `environ` is undone,
   which is how libuv gives a child its environment. */
weak hidden void __fork_handler(int);
hidden int __ure_true_fork(void);
pid_t __ure_fork(int again)
{
	pthread_t self = __pthread_self();
	static int tid;
	pid_t r;
	if (again) {
		self->tid = tid;
		__environ = ended->environment;
		r = back();
	} else {
		if (__fork_handler) __fork_handler(-1);
		if (!INNERMOST(self) && (r = __ure_true_fork()) != -ENOSYS && r != -ENOTSUP) {
			free(next);
			next = 0;
			if (!r) __ure_signals_forked();
			r = __syscall_ret(r);
			goto done;
		}
		tid = self->tid;
		r = begin(libc.threads_minus_1 ? BORROW_SHARED : BORROW_COPIED);
		if (!r) self->tid = __syscall(SYS_getpid);
	}
done:;
	int error = errno;
	if (__fork_handler) __fork_handler(!r);
	errno = error;
	return r;
}
