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
#define FROM_URE(n) __attribute__((__import_module__("ure_v0"), __import_name__(n)))
/* Tells the kernel, if `set`, and returns which signals the process ignores. */
FROM_URE("signals") int tell_kernel(int set, unsigned handled, unsigned ignored, unsigned blocked);
FROM_URE("take_signals") int take_signals(void);
FROM_URE("wait_for") int wait_for(int pid, int options, int *status);
FROM_URE("alarm") int set_alarm(int ms);
FROM_URE("pause") int wait_for_signal(void);

/* Those above are the C library's own, between threads. */
enum { URE_SIGNAL_SENDER = 0x10001 /* crates/runtime/src/linux.rs */, LAST = 31, NOTHING = -1 };
static struct k_sigaction actions[_NSIG];
static unsigned handled, ignored, blocked[2];
/* The signals whose handlers run, which wait meanwhile. */
static unsigned held;
static long interval[2];
static int known;

static unsigned bit(int n) { return 1u << (n - 1); }
/* Which signals a program ignores comes from the one that started it. */
static void learn(void)
{
	if (known) return;
	known = 1;
	ignored = tell_kernel(0, 0, 0, 0);
	for (int n = 1; n <= LAST; n++) if (ignored & bit(n)) actions[n].handler = SIG_IGN;
}
static void tell(void) { learn(); tell_kernel(1, handled, ignored, blocked[0]); }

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
/* A child that runs in this memory has a table of its own; the kernel keeps the two apart by itself. */
struct table { struct k_sigaction actions[_NSIG]; unsigned handled, ignored, blocked[2], held; long interval[2]; int known; };
_Static_assert(sizeof(struct table) <= sizeof(struct __ure_signals), "room for the table");
hidden void __ure_signals_save(struct __ure_signals *to)
{
	struct table *t = (void *)to;
	memcpy(t->actions, actions, sizeof actions);
	t->handled = handled; t->ignored = ignored; t->blocked[0] = blocked[0]; t->blocked[1] = blocked[1]; t->held = held;
	t->interval[0] = interval[0]; t->interval[1] = interval[1]; t->known = known;
	held = 0; interval[0] = interval[1] = 0;
}
hidden void __ure_signals_restore(const struct __ure_signals *from)
{
	const struct table *t = (const void *)from;
	memcpy(actions, t->actions, sizeof actions);
	handled = t->handled; ignored = t->ignored; blocked[0] = t->blocked[0]; blocked[1] = t->blocked[1]; held = t->held;
	interval[0] = t->interval[0]; interval[1] = t->interval[1]; known = t->known;
}
static void block(unsigned a, unsigned b)
{
	unsigned was = blocked[0];
	blocked[0] = a & ~(bit(SIGKILL) | bit(SIGSTOP)); blocked[1] = b;
	if (was != blocked[0]) tell();
}
hidden long __ure_sigprocmask(int how, const unsigned *set, unsigned *old)
{
	unsigned was[2] = { blocked[0], blocked[1] };
	if (set) switch (how) {
		case SIG_BLOCK: block(was[0] | set[0], was[1] | set[1]); break;
		case SIG_UNBLOCK: block(was[0] & ~set[0], was[1] & ~set[1]); break;
		case SIG_SETMASK: block(set[0], set[1]); break;
		default: return -EINVAL;
	}
	if (old) memcpy(old, was, sizeof was);
	return 0;
}
hidden long __ure_sigsuspend(const unsigned *set)
{
	unsigned was[2] = { blocked[0], blocked[1] };
	block(set[0], set[1]);
	wait_for_signal();
	block(was[0], was[1]);
	return -EINTR;
}
static siginfo_t about(int n)
{
	siginfo_t i = { .si_signo = n, .si_code = SI_KERNEL };
	int s, child = n == SIGCHLD ? wait_for(-1, WNOHANG | WUNTRACED | WCONTINUED | WNOWAIT, &s) : 0;
	i.si_pid = child > 0 ? child : __syscall(URE_SIGNAL_SENDER, n);
	if (i.si_pid > 0) i.si_uid = __syscall(SYS_getuid), i.si_code = SI_USER;
	if (child <= 0) return i;
	i.si_code = WIFEXITED(s) ? CLD_EXITED : WIFCONTINUED(s) ? CLD_CONTINUED : WIFSTOPPED(s) ? CLD_STOPPED : CLD_KILLED;
	i.si_status = WIFEXITED(s) ? WEXITSTATUS(s) : WIFCONTINUED(s) ? SIGCONT : WIFSTOPPED(s) ? WSTOPSIG(s) : WTERMSIG(s);
	return i;
}
/* Returns whether interrupted calls go on. */
__attribute__((__export_name__("ure_signals"))) int __ure_run_handlers(void)
{
	int restart = 1, error = errno;
	for (unsigned due; (held |= take_signals(), due = held & ~blocked[0]);) {
		int n = __builtin_ctz(due) + 1;
		held &= ~bit(n);
		struct k_sigaction a = actions[n];
		if (a.flags & SA_RESETHAND) __ure_sigaction(n, &(struct k_sigaction){0}, 0);
		if (!(a.flags & SA_RESTART)) restart = 0;
		if (n == SIGALRM && (interval[0] || interval[1])) set_alarm(interval[0] * 1000 + (interval[1] + 999) / 1000);
		ucontext_t context = {0};
		siginfo_t info = about(n);
		unsigned mask[2] = { a.mask[0], a.mask[1] };
		if (!(a.flags & SA_NODEFER)) mask[0] |= bit(n);
		__ure_sigprocmask(SIG_BLOCK, mask, (void *)&context.uc_sigmask);
		if (a.flags & SA_SIGINFO) ((void (*)(int, siginfo_t *, void *))a.handler)(n, &info, &context);
		else if (a.handler != SIG_DFL && a.handler != SIG_IGN) a.handler(n);
		__ure_sigprocmask(SIG_SETMASK, (void *)&context.uc_sigmask, 0);
	}
	errno = error;
	return restart;
}
/* Four numbers: the seconds and microseconds of the interval, and of the time left. */
hidden long __ure_itimer(int which, const long *set, long *old)
{
	if (which) return which < 3 ? -ENOSYS : -EINVAL;
	int left = set ? set_alarm(set[2] || set[3] ? set[2] * 1000 + (set[3] + 999) / 1000 : NOTHING) : set_alarm(NOTHING);
	if (left < 0) return left;
	if (!set && left) set_alarm(left);
	if (old) { long was[4] = { interval[0], interval[1], left / 1000, left % 1000 * 1000 }; memcpy(old, was, sizeof was); }
	if (set) { interval[0] = set[0]; interval[1] = set[1]; }
	return 0;
}
