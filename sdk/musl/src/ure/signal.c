/* Signals. The kernel keeps the masks of the process and decides what a signal does; if there is a handler, the runtime calls
   `ure_signals` at the end of the system call during which the signal arrived. The table of handlers is here, so that a fork
   copies it and an exec forgets it. */
#include <errno.h>
#include <signal.h>
#include <string.h>
#include <sys/wait.h>
#include <ucontext.h>
#include "ksigaction.h"
#include "syscall.h"
#include "borrow.h"
#include "ure.h"
#include "ure_threads.h"
#define FROM_URE(n) __attribute__((__import_module__("ure_v0"), __import_name__(n)))
/* Tells the kernel, if `set`, and returns which signals the process ignores. */
FROM_URE("signals") int __ure_import_tell_kernel(int set, unsigned handled, unsigned ignored, unsigned blocked);
FROM_URE("take_signals") int __ure_import_take_signals(void);
FROM_URE("wait_for") int __ure_import_wait_for(int pid, int options, int *status);
FROM_URE("alarm") int __ure_import_alarm_real(int ms);
FROM_URE("cpu_alarm") int __ure_import_alarm_computing(int signal, int ms);
FROM_URE("pause") int __ure_import_wait_for_signal(void);

/* Those above are the C library's own, between threads. */
enum { URE_SIGNAL_SENDER = 0x10001 /* crates/runtime/src/linux.rs */, LAST = 31, NOTHING = -1 };
extern hidden const char __cp_begin[1], __cp_cancel[1];
/* What a process has. A child that runs in this memory has its own (in its `struct __ure_borrow`), which the thread that made it uses
   meanwhile, while other threads go on with the parent's. */
struct table {
	struct k_sigaction actions[_NSIG];
	unsigned handled, ignored;
	/* The mask that the kernel has: what no thread wants now. */
	unsigned told;
	/* Of the timers for time that passes, that the program computes, and the same with the system's part, which URE does not tell apart. */
	long interval[3][2];
	int known;
};
static struct table process;
struct saved { struct table table; struct __ure_thread thread; };
_Static_assert(sizeof(struct saved) <= sizeof(struct __ure_signals), "room for the table");
static struct table *here(void) { struct __ure_borrow *b = (void *)__pthread_self()->sysinfo; return b ? &((struct saved *)&b->signals)->table : &process; }
static void copy_table(struct table *to) { *to = *here(); memset(to->interval, 0, sizeof to->interval); }
#define actions (here()->actions)
#define handled (here()->handled)
#define ignored (here()->ignored)
#define told (here()->told)
#define interval (here()->interval)
#define known (here()->known)
static const int timer_signal[3] = { SIGALRM, SIGVTALRM, SIGPROF };
static int set_alarm(int which, int ms) { return which ? __ure_import_alarm_computing(timer_signal[which], ms) : __ure_import_alarm_real(ms); }
static int milliseconds(const long *t) { return t[0] * 1000 + (t[1] + 999) / 1000; }
hidden _Thread_local struct __ure_thread __ure_mine;
#define mine __ure_mine
static struct __ure_thread *all;
static unsigned bit(int n) { return 1u << ((n - 1) & 31); }
static int word(int n) { return n > 32; }
/* Which signals a program ignores comes from the one that started it. */
static void learn(void)
{
	if (known) return;
	known = 1;
	ignored = __ure_import_tell_kernel(0, 0, 0, 0);
	for (int n = 1; n <= LAST; n++) if (ignored & bit(n)) actions[n].handler = SIG_IGN;
}
static unsigned blocked_by_all(void)
{
	unsigned b = mine.blocked[0];
	if (!__ure_is_child()) for (struct __ure_thread *t = all; t; t = t->next) if (!t->aside) b &= t->blocked[0];
	return b;
}
static void tell(void) { learn(); __ure_import_tell_kernel(1, handled, ignored, told = blocked_by_all()); }

hidden long __ure_sigaction(int n, const void *set, void *old)
{
	if (n < 1 || n >= _NSIG || (set && (n == SIGKILL || n == SIGSTOP))) return -EINVAL;
	learn();
	struct k_sigaction was = actions[n];
	if (set) {
		actions[n] = *(const struct k_sigaction *)set;
		if (n <= LAST) {
			handled &= ~bit(n); ignored &= ~bit(n);
			if (actions[n].handler == SIG_IGN) ignored |= bit(n); else if (actions[n].handler != SIG_DFL) handled |= bit(n);
			tell();
		}
	}
	if (old) memcpy(old, &was, sizeof was);
	return 0;
}
/* Before the child becomes this thread's process, and after it was. */
hidden void __ure_signals_save(struct __ure_signals *to)
{
	struct saved *t = (void *)to;
	copy_table(&t->table); t->thread = mine;
	memset(mine.held, 0, sizeof mine.held);
}
hidden void __ure_signals_restore(const struct __ure_signals *from)
{
	const struct saved *t = (const void *)from;
	struct __ure_thread *next = mine.next;
	unsigned held[2] = { mine.held[0], mine.held[1] };
	/* Other threads may have ended, or sent this one a signal, meanwhile. */
	mine = t->thread; mine.next = next; mine.held[0] |= held[0]; mine.held[1] |= held[1];
	if (blocked_by_all() != told) tell();
}
/* A child has only the thread that made it. */
hidden void __ure_signals_forked(void)
{
	memset(interval, 0, sizeof interval);
	memset(mine.held, 0, sizeof mine.held);
	all = mine.next = 0; mine.aside = 0;
	if (blocked_by_all() != told) tell();
}
hidden void __ure_signals_child(void) { if (told != mine.blocked[0]) tell(); }

/* A new thread blocks what the one that makes it blocks. */
hidden void __ure_thread_added(pthread_t of)
{
	struct __ure_thread *t = (void *)((char *)of->dtv + ((char *)&mine - (char *)__pthread_self()->dtv));
	if (!all) { mine.of = __pthread_self(); all = &mine; }
	*t = (struct __ure_thread){ .blocked = { mine.blocked[0], mine.blocked[1] }, .of = of };
	struct __ure_thread **last = &all;
	while (*last) last = &(*last)->next;
	*last = t;
}
static long kill_self(int n) { return __ure_ask(SYS_kill, __ure_ask(SYS_getpid, 0, 0, 0, 0, 0, 0), n, 0, 0, 0, 0); }
static void hold(struct __ure_thread *t, int n, int directed)
{
	t->held[word(n)] |= bit(n);
	if (directed) t->directed[word(n)] |= bit(n);
	if (t != &mine && __ure_interrupt && ((~t->blocked[word(n)] | t->waits[word(n)]) & bit(n))) __ure_interrupt(t->of);
}
/* A signal for the process goes to a thread that does not block it, rather the first one. */
static void route(int n)
{
	struct __ure_thread *t = all ? all : &mine;
	while (t && (t->aside || t->blocked[word(n)] & bit(n))) t = t->next;
	if (t) hold(t, n, 0); else if (n <= LAST) kill_self(n); else hold(all ? all : &mine, n, 0);
}
hidden void __ure_thread_gone(void)
{
	if (__ure_libraries_end) __ure_libraries_end();
	struct __ure_thread **p = &all;
	while (*p && *p != &mine) p = &(*p)->next;
	if (!*p) return;
	*p = mine.next;
	for (int n = 1; n < _NSIG; n++) if (mine.held[word(n)] & ~mine.directed[word(n)] & bit(n)) route(n);
	mine.held[0] = mine.held[1] = 0;
}
/* For programs whose threads stand for stacks of one thread, of which one runs at a time: `to` goes on instead of the caller, with the
   same mask, and gets the signals. */
void ure_signals_follow(pthread_t to)
{
	struct __ure_thread *t = all;
	while (t && t->of != to) t = t->next;
	if (!t || t == &mine) return;
	memcpy(t->blocked, mine.blocked, sizeof t->blocked);
	t->aside = 0; mine.aside = 1;
}
hidden long __ure_signal_self(int n) { learn(); if (actions[n].handler != SIG_IGN) route(n); return 0; }
hidden long __ure_tkill(int tid, int n)
{
	if (n < 0 || n >= _NSIG || tid <= 0) return -EINVAL;
	if (__ure_is_child()) return kill_self(n);
	struct __ure_thread *t = all;
	while (t && t->of->tid != tid) t = t->next;
	if (!all && tid == __pthread_self()->tid) t = &mine;
	if (!t) return -ESRCH;
	if (!n) return 0;
	if (n == SIGKILL || n == SIGSTOP || n == SIGCONT) return kill_self(n);
	learn();
	if (!(t->blocked[word(n)] & bit(n))) {
		if (actions[n].handler == SIG_IGN) return 0;
		if (actions[n].handler == SIG_DFL && n <= LAST) return kill_self(n);
	/* When all threads block it, it waits in the kernel, where it can be seen from outside, and signalfd finds it. */
	} else if (n <= LAST && blocked_by_all() & bit(n)) return kill_self(n);
	hold(t, n, 1);
	return 0;
}
static void block(unsigned a, unsigned b)
{
	mine.blocked[0] = a & ~(bit(SIGKILL) | bit(SIGSTOP)); mine.blocked[1] = b;
	if (blocked_by_all() != told) tell();
}
hidden long __ure_sigprocmask(int how, const unsigned *set, unsigned *old)
{
	unsigned was[2] = { mine.blocked[0], mine.blocked[1] };
	if (set) switch (how) {
		case SIG_BLOCK: block(was[0] | set[0], was[1] | set[1]); break;
		case SIG_UNBLOCK: block(was[0] & ~set[0], was[1] & ~set[1]); break;
		case SIG_SETMASK: block(set[0], set[1]); break;
		default: return -EINVAL;
	}
	if (old) memcpy(old, was, sizeof was);
	return 0;
}
/* Waits with another mask. Signals that this one lets through and that came before end the wait at once. */
static long with_mask(const unsigned *set, long (*wait)(const long *), const long *args)
{
	unsigned was[2] = { mine.blocked[0], mine.blocked[1] }, ran = mine.ran;
	block(set[0], set[1]);
	if (!__ure_is_child()) __ure_run_handlers();
	long r = ran == mine.ran ? wait(args) : -EINTR;
	block(was[0], was[1]);
	return r;
}
static long until_handled(const long *none) { unsigned ran = mine.ran; do __ure_import_wait_for_signal(); while (ran == mine.ran && !__ure_is_child()); return -EINTR; }
hidden long __ure_sigsuspend(const unsigned *set) { return with_mask(set, until_handled, 0); }
static long ask_all(const long *a) { return __ure_ask(a[0], a[1], a[2], a[3], a[4], a[5], a[6]); }
hidden long __ure_masked(const unsigned *mask, long n, long a, long b, long c, long d, long e, long f) { return with_mask(mask, ask_all, (long[]){ n, a, b, c, d, e, f }); }
hidden long __ure_sigpending(unsigned *set, unsigned long size)
{
	long r = __ure_ask(SYS_rt_sigpending, (long)set, size, 0, 0, 0, 0);
	if (!r && size == _NSIG / 8) set[0] |= mine.held[0], set[1] |= mine.held[1];
	return r;
}
static int take(const unsigned *set, siginfo_t *info)
{
	for (int n = 1; n < _NSIG; n++) if (mine.held[word(n)] & set[word(n)] & bit(n)) {
		mine.held[word(n)] &= ~bit(n);
		if (info) { memset(info, 0, sizeof *info); info->si_signo = n; info->si_code = SI_TKILL; info->si_pid = __ure_ask(SYS_getpid, 0, 0, 0, 0, 0, 0); info->si_uid = __ure_ask(SYS_getuid, 0, 0, 0, 0, 0, 0); }
		return n;
	}
	return 0;
}
hidden long __ure_sigtimedwait(const unsigned *set, void *info, const void *time, unsigned long size)
{
	int n = take(set, info);
	if (n) return n;
	mine.waits[0] = set[0]; mine.waits[1] = set[1];
	long r = __ure_ask(SYS_rt_sigtimedwait_time64, (long)set, (long)info, (long)time, size, 0, 0);
	mine.waits[0] = mine.waits[1] = 0;
	return r == -EINTR && (n = take(set, info)) ? n : r;
}
static siginfo_t about(int n, int directed)
{
	if (n > LAST || directed) return (siginfo_t){ .si_signo = n, .si_code = directed ? SI_TKILL : SI_USER, .si_pid = __syscall(SYS_getpid), .si_uid = __syscall(SYS_getuid) };
	siginfo_t i = { .si_signo = n, .si_code = SI_KERNEL };
	int s, child = n == SIGCHLD ? __ure_import_wait_for(-1, WNOHANG | WUNTRACED | WCONTINUED | WNOWAIT, &s) : 0;
	i.si_pid = child > 0 ? child : __syscall(URE_SIGNAL_SENDER, n);
	if (i.si_pid > 0) i.si_uid = __syscall(SYS_getuid), i.si_code = SI_USER;
	if (child <= 0) return i;
	i.si_code = WIFEXITED(s) ? CLD_EXITED : WIFCONTINUED(s) ? CLD_CONTINUED : WIFSTOPPED(s) ? CLD_STOPPED : CLD_KILLED;
	i.si_status = WIFEXITED(s) ? WEXITSTATUS(s) : WIFCONTINUED(s) ? SIGCONT : WIFSTOPPED(s) ? WSTOPSIG(s) : WTERMSIG(s);
	return i;
}
__asm__(".globaltype __stack_pointer, i32\n");
static char *stack_now(void) { char *p; __asm__("global.get __stack_pointer\n\tlocal.set %0" : "=r"(p)); return p; }
static void stack_set(char *p) { __asm__("local.get %0\n\tglobal.set __stack_pointer" : : "r"(p)); }
static int on_alt(void) { char *p = stack_now(); return mine.alt && p > mine.alt && p <= mine.alt + mine.alt_size; }
hidden long __ure_sigaltstack(const void *set, void *old)
{
	const stack_t *s = set;
	stack_t was = { .ss_sp = mine.alt, .ss_size = mine.alt_size, .ss_flags = !mine.alt ? SS_DISABLE : on_alt() ? SS_ONSTACK : 0 };
	if (s) {
		if (on_alt()) return -EPERM;
		if (s->ss_flags & ~(SS_DISABLE | SS_ONSTACK)) return -EINVAL;
		if (!(s->ss_flags & SS_DISABLE) && s->ss_size < MINSIGSTKSZ) return -ENOMEM;
		mine.alt = s->ss_flags & SS_DISABLE ? 0 : s->ss_sp; mine.alt_size = s->ss_size;
	}
	if (old) memcpy(old, &was, sizeof was);
	return 0;
}
/* Programs install handlers of other types than SA_SIGINFO promises: with three arguments, with none, or giving a value. A call by the
   processor's own convention works anyway; WebAssembly's checks the type, so this looks at what the handler is. */
static __attribute__((__target__("gc"))) void handle(void *f, int n, siginfo_t *info, void *context)
{
#define IS(type) __builtin_wasm_test_function_pointer_signature((type)f)
	typedef void plain(int), full(int, siginfo_t *, void *), none(void);
	typedef int gives(int), full_gives(int, siginfo_t *, void *), none_gives(void);
	if (IS(full *)) ((full *)f)(n, info, context);
	else if (IS(none *)) ((none *)f)();
	else if (IS(gives *)) ((gives *)f)(n);
	else if (IS(none_gives *)) ((none_gives *)f)();
	else if (IS(full_gives *)) ((full_gives *)f)(n, info, context);
	else ((plain *)f)(n);
#undef IS
}
/* A handler that leaves by a jump takes the old stack with it. */
static __attribute__((__noinline__)) void call(const struct k_sigaction *a, int n, siginfo_t *info, void *context)
{
	char *was = stack_now();
	if (a->flags & SA_ONSTACK && mine.alt && !on_alt()) stack_set((char *)((uintptr_t)(mine.alt + mine.alt_size) & -16));
	handle(a->handler, n, info, context);
	stack_set(was);
}
/* Runs what this thread has to handle. Returns 2 if that was nothing, or 4, and 5 if interrupted calls go on. */
__attribute__((__export_name__("ure_signals"))) int __ure_run_handlers(void)
{
	int restart = 1, any = 0, error = errno;
	/* A handler of the parent's, whose thread is the child just now. The kernel keeps the signal. */
	if (__ure_is_child()) return 2;
	for (;;) {
		for (unsigned came = __ure_import_take_signals(); came; came &= came - 1) route(__builtin_ctz(came) + 1);
		unsigned low = mine.held[0] & ~mine.blocked[0], high = mine.held[1] & ~mine.blocked[1];
		if (!low && !high) break;
		int n = low ? __builtin_ctz(low) + 1 : __builtin_ctz(high) + 33, directed = !!(mine.directed[word(n)] & bit(n));
		mine.held[word(n)] &= ~bit(n); mine.directed[word(n)] &= ~bit(n);
		struct k_sigaction a = actions[n];
		if (a.handler == SIG_IGN) continue;
		if (a.handler == SIG_DFL) { if (n <= LAST) kill_self(n); else __syscall(SYS_exit_group, 128 + n); continue; }
		any = 1;
		if (a.flags & SA_RESETHAND) __ure_sigaction(n, &(struct k_sigaction){0}, 0);
		if (!(a.flags & SA_RESTART)) restart = 0;
		for (int w = 0; w < 3; w++) if (n == timer_signal[w] && !directed && (interval[w][0] || interval[w][1])) set_alarm(w, milliseconds(interval[w]));
		ucontext_t context = {0};
		unsigned mask[2] = { a.mask[0], a.mask[1] };
		if (!(a.flags & SA_NODEFER)) mask[word(n)] |= bit(n);
		/* Before the first system call here, at whose end the next signal would come first. */
		__ure_sigprocmask(SIG_BLOCK, mask, (void *)&context.uc_sigmask);
		siginfo_t info = about(n, directed);
		/* musl's handler for pthread_cancel looks where the thread is, and sends it elsewhere to end the call. */
		int cancellable = mine.cancellable;
		if (cancellable) context.uc_mcontext.MC_PC = (unsigned long)__cp_begin;
		mine.cancellable = 0;
		call(&a, n, &info, &context);
		__ure_sigprocmask(SIG_SETMASK, (void *)&context.uc_sigmask, 0);
		mine.cancellable = cancellable;
		if (cancellable && context.uc_mcontext.MC_PC == (unsigned long)__cp_cancel) restart = 0;
	}
	errno = error;
	if (!any) return 2;
	mine.ran++; mine.restart = restart;
	return 4 | restart;
}
/* Four numbers: the seconds and microseconds of the interval, and of the time left. */
hidden long __ure_itimer(int which, const long *set, long *old)
{
	if (which < 0 || which > 2) return -EINVAL;
	int left = set_alarm(which, set && (set[2] || set[3]) ? milliseconds(set + 2) : NOTHING);
	if (left < 0) return left;
	if (!set && left) set_alarm(which, left);
	if (old) { long was[4] = { interval[which][0], interval[which][1], left / 1000, left % 1000 * 1000 }; memcpy(old, was, sizeof was); }
	if (set) memcpy(interval[which], set, sizeof interval[which]);
	return 0;
}
