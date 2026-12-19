/* Signals. The kernel keeps the masks and decides what a signal does. If the program has a handler for it, the runtime calls
   `ure_signals` below at the end of the system call during which the signal arrived. */
#include "ure.h"
#include <setjmp.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include <wasi/api.h>

enum { LAST = 31 };
static struct sigaction actions[LAST + 1];
static uint32_t handled, ignored;
static sigset_t blocked;
static struct itimerval timer;
static int known;

/* The macros SIG_ERR and SIG_IGN are the addresses of these. */
void __SIG_ERR(int n) { (void)n; abort(); }
void __SIG_IGN(int n) { (void)n; }

static uint32_t bit(int n) { return 1u << (n - 1); }
static int valid(int n) { if (n > 0 && n <= 64) return 1; errno = EINVAL; return 0; }
/* Which signals a program ignores is inherited from the one that started it. */
static void learn(void) {
  if (known) return;
  known = 1;
  ignored = ure_signals(0, 0, 0, 0);
  for (int n = 1; n <= LAST; n++) if (ignored & bit(n)) actions[n].sa_handler = SIG_IGN;
}
static void tell(void) { learn(); ure_signals(1, handled, ignored, (uint32_t)blocked); }

static siginfo_t about(int n) {
  siginfo_t i = {.si_signo = n, .si_code = SI_USER};
  int s;
  if (n != SIGCHLD || (i.si_pid = ure_wait_for(-1, WNOHANG | WUNTRACED | WCONTINUED | WNOWAIT, &s)) <= 0) return i;
  i.si_uid = getuid();
  i.si_code = WIFEXITED(s) ? CLD_EXITED : WIFCONTINUED(s) ? CLD_CONTINUED : WIFSTOPPED(s) ? CLD_STOPPED : CLD_KILLED;
  i.si_status = WIFEXITED(s) ? WEXITSTATUS(s) : WIFCONTINUED(s) ? SIGCONT : WIFSTOPPED(s) ? WSTOPSIG(s) : WTERMSIG(s);
  return i;
}
/* What waits while handlers run: the signals of those handlers, and what they asked to hold back. */
static uint32_t busy, held;
void ure_handler_left(void) {
  uint32_t again = held;
  busy = held = 0;
  for (int n = 1; again && n <= LAST; n++) if (again & bit(n)) raise(n);
}
__attribute__((export_name("ure_signals"))) int ure_run_handlers(void) {
  int restart = 1, error = errno;
  for (uint32_t due; (held |= ure_take_signals(), due = held & ~busy);) {
    int n = __builtin_ctz(due) + 1;
    held &= ~bit(n);
    struct sigaction a = actions[n];
    if (a.sa_flags & (int)SA_RESETHAND) { actions[n] = (struct sigaction){0}; handled &= ~bit(n); tell(); }
    if (!(a.sa_flags & SA_RESTART)) restart = 0;
    if (n == SIGALRM && (timer.it_interval.tv_sec || timer.it_interval.tv_usec)) ure_alarm(timer.it_interval.tv_sec * 1000 + timer.it_interval.tv_usec / 1000);
    uint32_t was = busy;
    busy |= (uint32_t)a.sa_mask | (a.sa_flags & SA_NODEFER ? 0 : bit(n));
    if (a.sa_flags & SA_SIGINFO) { siginfo_t info = about(n); a.sa_sigaction(n, &info, NULL); }
    else if (a.sa_handler != SIG_DFL && a.sa_handler != SIG_IGN) a.sa_handler(n);
    busy = was;
  }
  errno = error;
  return restart;
}

int sigaction(int n, const struct sigaction *restrict set, struct sigaction *restrict old) {
  if (!valid(n)) return -1;
  if (n > LAST || ((n == SIGKILL || n == SIGSTOP) && set)) { errno = EINVAL; return -1; }
  learn();
  struct sigaction was = actions[n];
  if (set) {
    actions[n] = *set;
    handled &= ~bit(n); ignored &= ~bit(n);
    if (set->sa_handler == SIG_IGN) ignored |= bit(n); else if (set->sa_handler != SIG_DFL) handled |= bit(n);
    tell();
  }
  if (old) *old = was;
  return 0;
}
void (*signal(int n, void (*f)(int)))(int) {
  struct sigaction a = {.sa_handler = f, .sa_flags = SA_RESTART}, old;
  return sigaction(n, &a, &old) < 0 ? SIG_ERR : old.sa_handler;
}
/* The C library has these under its own emulation, which must stay out. */
void (*bsd_signal(int n, void (*f)(int)))(int) { return signal(n, f); }
void (*__sysv_signal(int n, void (*f)(int)))(int) { return signal(n, f); }
int siginterrupt(int n, int on) { struct sigaction a; if (sigaction(n, NULL, &a) < 0) return -1; a.sa_flags = on ? a.sa_flags & ~SA_RESTART : a.sa_flags | SA_RESTART; return sigaction(n, &a, NULL); }
int raise(int n) { return kill(getpid(), n); }
/* As on Unix: a handler has its say, but cannot prevent the end. */
_Noreturn void abort(void) {
  sigset_t s = 1ull << (SIGABRT - 1);
  sigprocmask(SIG_UNBLOCK, &s, NULL);
  raise(SIGABRT);
  signal(SIGABRT, SIG_DFL);
  raise(SIGABRT);
  __builtin_trap();
}
int kill(pid_t pid, int n) { return result(ure_kill(pid, n)); }
int killpg(pid_t group, int n) { if (group < 0) { errno = EINVAL; return -1; } return kill(-group, n); }
int sigprocmask(int how, const sigset_t *restrict set, sigset_t *restrict old) {
  sigset_t was = blocked;
  if (set) {
    switch (how) {
      case SIG_BLOCK: blocked |= *set; break;
      case SIG_UNBLOCK: blocked &= ~*set; break;
      case SIG_SETMASK: blocked = *set; break;
      default: errno = EINVAL; return -1;
    }
    if ((uint32_t)was != (uint32_t)blocked) tell();
  }
  if (old) *old = was;
  return 0;
}
int pthread_sigmask(int how, const sigset_t *restrict set, sigset_t *restrict old) { return sigprocmask(how, set, old) < 0 ? errno : 0; }
/* The C library's cannot be interrupted: it reports an unknown error. */
int clock_nanosleep(clockid_t clock, int flags, const struct timespec *t, struct timespec *left) {
  if (t->tv_nsec < 0 || t->tv_nsec >= 1000000000 || t->tv_sec < 0) return EINVAL;
  __wasi_clockid_t id = clock == CLOCK_REALTIME ? __WASI_CLOCKID_REALTIME : __WASI_CLOCKID_MONOTONIC;
  __wasi_timestamp_t start, now, time = t->tv_sec * 1000000000ull + t->tv_nsec, end;
  if (__wasi_clock_time_get(id, 1, &start)) return EINVAL;
  end = flags & TIMER_ABSTIME ? time : start + time;
  if (end <= start) return 0;
  __wasi_subscription_t s = {.u = {.tag = __WASI_EVENTTYPE_CLOCK, .u.clock = {.id = id, .timeout = end - start}}};
  __wasi_event_t e;
  size_t n;
  int error = __wasi_poll_oneoff(&s, &e, 1, &n);
  if (!error) error = e.error;
  if (!error) return 0;
  if (__wasi_clock_time_get(id, 1, &now)) return error;
  if (left && !(flags & TIMER_ABSTIME)) { uint64_t l = now < end ? end - now : 0; *left = (struct timespec){l / 1000000000, l % 1000000000}; }
  return error;
}
int nanosleep(const struct timespec *t, struct timespec *left) { int e = clock_nanosleep(CLOCK_REALTIME, 0, t, left); if (!e) return 0; errno = e; return -1; }
int pause(void) { return result(ure_pause()); }
int sigsuspend(const sigset_t *set) {
  sigset_t was;
  sigprocmask(SIG_SETMASK, set, &was);
  pause();
  sigprocmask(SIG_SETMASK, &was, NULL);
  errno = EINTR;
  return -1;
}
/* The kernel does not say what it holds back. */
int sigpending(sigset_t *s) { *s = 0; return 0; }
/* A thread whose turn is over has this set (threads.c). */
volatile int ure_poll_soon;
void ure_poll_signals(void) { static unsigned calls; if (!(++calls & 255) || ure_poll_soon) { ure_poll_soon = 0; ure_check_signals(); } }

int sigemptyset(sigset_t *s) { *s = 0; return 0; }
int sigfillset(sigset_t *s) { *s = ~0ull; return 0; }
int sigaddset(sigset_t *s, int n) { if (!valid(n)) return -1; *s |= 1ull << (n - 1); return 0; }
int sigdelset(sigset_t *s, int n) { if (!valid(n)) return -1; *s &= ~(1ull << (n - 1)); return 0; }
int sigismember(const sigset_t *s, int n) { return valid(n) ? (*s >> (n - 1)) & 1 : -1; }

int setitimer(int which, const struct itimerval *restrict set, struct itimerval *restrict old) {
  if (which != ITIMER_REAL) { errno = EINVAL; return -1; }
  int ms = set->it_value.tv_sec * 1000 + (set->it_value.tv_usec + 999) / 1000, left = ure_alarm(ms ? ms : UNCHANGED);
  if (left < 0) return result(left);
  if (old) *old = (struct itimerval){timer.it_interval, {left / 1000, left % 1000 * 1000}};
  timer = *set;
  return 0;
}
int getitimer(int which, struct itimerval *now) {
  if (which != ITIMER_REAL) { errno = EINVAL; return -1; }
  int left = ure_alarm(UNCHANGED);
  if (left > 0) ure_alarm(left);
  *now = (struct itimerval){timer.it_interval, {left / 1000, left % 1000 * 1000}};
  return 0;
}
unsigned alarm(unsigned s) { struct itimerval to = {.it_value.tv_sec = s}, was; return setitimer(ITIMER_REAL, &to, &was) < 0 ? 0 : was.it_value.tv_sec + (was.it_value.tv_usec > 0); }
