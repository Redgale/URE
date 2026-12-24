/* What threads do with signals, cancellation and locks. Prints the same as on Linux. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define SAY(...) (printf(__VA_ARGS__), fflush(stdout))
static pthread_t seen;
static volatile int count;
static sem_t started, never;
static int pipes[2];
static void note(int n) { (void)n; seen = pthread_self(); count++; }
static void on(int n, int flags) { struct sigaction a = { .sa_handler = note, .sa_flags = flags }; sigaction(n, &a, 0); }
static void ms(int n) { nanosleep(&(struct timespec){ n / 1000, n % 1000 * 1000000 }, 0); }
static int blocks(int n) { sigset_t s; pthread_sigmask(SIG_BLOCK, 0, &s); return sigismember(&s, n); }
static void block(int how, int n) { sigset_t s; sigemptyset(&s); sigaddset(&s, n); pthread_sigmask(how, &s, 0); }

static _Thread_local int seven = 7; static _Thread_local _Alignas(1024) int wide = 3; static _Thread_local char room[3000];
static void *own(void *p)
{
	int at = (unsigned long)&wide % 1024, sum = 0; for (unsigned i = 0; i < sizeof room; i++) sum += room[i];
	SAY("own variables: %d %d %d %d\n", seven, wide, at, sum); seven++; wide++; memset(room, 1, sizeof room); return p;
}
static char other_stack[65536];
static void on_other(int n) { char here; stack_t s; sigaltstack(0, &s); SAY("signal %d on the other stack: %d %d\n", n, &here >= other_stack && &here < other_stack + sizeof other_stack, s.ss_flags == SS_ONSTACK); }
static void *nothing(void *p) { return p; }
static void *masks(void *p) { int was = blocks(SIGUSR2); block(SIG_BLOCK, SIGTERM); *(int *)p = was * 10 + blocks(SIGTERM); return 0; }

static void *in_read(void *p) { char c; sem_post(&started); errno = 0; long r = read(pipes[0], &c, 1); SAY("read %ld %s\n", r, r < 0 && errno == EINTR ? "EINTR" : "-"); return p; }
static void *in_sleep(void *p) { struct timespec left = {0}; sem_post(&started); int r = nanosleep(&(struct timespec){ 20, 0 }, &left); SAY("sleep %d, much is left: %d\n", r, left.tv_sec >= 15); return p; }
static void *in_sem(void *p) { sem_post(&started); int r = sem_wait(&never); SAY("sem %d %s\n", r, errno == EINTR ? "EINTR" : "-"); return p; }
static void at_thread(void *(*f)(void *), const char *name)
{
	pthread_t t; int before = count;
	pthread_create(&t, 0, f, 0); sem_wait(&started); ms(30);
	pthread_kill(t, SIGUSR1); pthread_join(t, 0);
	SAY("%s: ran %d, on it %d\n", name, count - before, !!pthread_equal(seen, t));
}

static void clean(void *p) { SAY("clean %s\n", (char *)p); }
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t cond = PTHREAD_COND_INITIALIZER;
static void unlock(void *p) { SAY("unlock %d\n", pthread_mutex_unlock(p)); }
static void *cancelled(void *p)
{
	static char *const names[] = { "read", "sleep", "sem", "cond", "test" };
	int kind = *(int *)p; char c;
	pthread_cleanup_push(clean, names[kind]);
	sem_post(&started);
	if (kind == 0 && read(pipes[0], &c, 1)) SAY("?\n");
	if (kind == 1) sleep(20);
	if (kind == 2) sem_wait(&never);
	if (kind == 3) { pthread_mutex_lock(&lock); pthread_cleanup_push(unlock, &lock); for (;;) pthread_cond_wait(&cond, &lock); pthread_cleanup_pop(1); }
	if (kind == 4) { pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, 0); ms(60); SAY("still here\n"); pthread_setcancelstate(PTHREAD_CANCEL_ENABLE, 0); pthread_testcancel(); }
	SAY("not cancelled\n");
	pthread_cleanup_pop(0);
	return 0;
}
static void *waits_for(void *p) { sigset_t s; int n = 0; sigemptyset(&s); sigaddset(&s, SIGHUP); sem_post(&started); sigwait(&s, &n); *(int *)p = n; return 0; }
static void *takes(void *p) { block(SIG_UNBLOCK, SIGUSR2); sem_post(&started); sem_wait(&never); return p; }
static void *quiet(void *p) { sigset_t s; sigfillset(&s); pthread_sigmask(SIG_BLOCK, &s, 0); sem_wait(p); return 0; }
static void *changes(void *p) { sigset_t s; for (int i = 0; i < 30; i++) { sigemptyset(&s); pthread_sigmask(SIG_SETMASK, &s, 0); ms(1); sigfillset(&s); pthread_sigmask(SIG_SETMASK, &s, 0); ms(1); } sigemptyset(&s); pthread_sigmask(SIG_SETMASK, &s, 0); while (sem_wait(p)) {} return 0; }
/* Children are made, with all signals blocked meanwhile, while other threads change what they block. */
static void children(void)
{
	sem_t end; pthread_t t[4]; int all = 0; sem_init(&end, 0, 0); on(SIGCHLD, SA_RESTART); count = 0;
	for (int i = 0; i < 4; i++) {
		pthread_create(&t[i], 0, changes, &end);
		sigset_t full, was; sigfillset(&full); pthread_sigmask(SIG_BLOCK, &full, &was);
		pid_t c = fork();
		if (!c) { signal(SIGCHLD, SIG_DFL); ms(90); _exit(i); }
		pthread_sigmask(SIG_SETMASK, &was, 0);
		int st; for (int k = 0; k < 100 && count <= i; k++) ms(10);
		all += waitpid(c, &st, 0) == c && WEXITSTATUS(st) == i;
	}
	/* libuv gives a child its environment so. The parent keeps its own, while its threads go on. */
	extern char **environ; char **mine = environ, *theirs[] = { "ONLY=child", 0 }; setenv("ONLY", "parent", 1); mine = environ; pid_t c = fork();
	if (!c) { environ = theirs; execl("/bin/sh", "sh", "-c", "test \"$ONLY\" = child", (char *)0); _exit(127); }
	int left; waitpid(c, &left, 0); SAY("environment: %d %d %s\n", WEXITSTATUS(left), environ == mine, environ == mine ? getenv("ONLY") : "lost");
	for (int i = 0; i < 4; i++) sem_post(&end);
	for (int i = 0; i < 4; i++) pthread_join(t[i], 0);
	SAY("children: %d, signals: %d\n", all, count);
}
/* A handler that waits, again and again, while the first thread is in the middle of calls that are short. */
static volatile int handling, crossed;
static volatile int stop;
/* The next one comes some time after this one has ended, so that the first thread gets on however slow the computer is. */
static void next_alarm(void) { setitimer(ITIMER_REAL, &(struct itimerval){ { 0, 0 }, { 0, 4000 } }, 0); }
static void on_alarm(int n) { (void)n; handling++; ms(2); if (write(pipes[1], "a", 1) != 1) crossed++; handling--; if (!stop) next_alarm(); }
static void alarms(void)
{
	sem_t end; pthread_t t; char c; int bad = 0, i = 0; sem_init(&end, 0, 0); pthread_create(&t, 0, quiet, &end);
	struct sigaction a = { .sa_handler = on_alarm, .sa_flags = SA_RESTART }; sigaction(SIGALRM, &a, 0);
	next_alarm();
	struct timespec until; clock_gettime(CLOCK_REALTIME, &until); until.tv_nsec += 50000000; if (until.tv_nsec >= 1000000000) until.tv_sec++, until.tv_nsec -= 1000000000;
	sem_timedwait(&never, &until);
	for (; i < 1500; i++) { int fd = open("/dev/null", O_RDONLY); struct stat s; bad += fd < 0 || fstat(fd, &s) || close(fd) || handling; if (i % 100 == 0) ms(3); }
	stop = 1; ms(30);
	fcntl(pipes[0], F_SETFL, O_NONBLOCK); int got = 0; while (read(pipes[0], &c, 1) == 1) got++; fcntl(pipes[0], F_SETFL, 0);
	sem_post(&end); pthread_join(t, 0); SAY("calls: %d, bad: %d %d, alarms: %d\n", i, bad, crossed, got > 3);
}
static void *dies(void *p) { pthread_mutex_lock(p); return 0; }

/* Where the stack of whoever asks is, as garbage collectors want to know. */
static void *stack_of(void *name)
{
	pthread_attr_t a; void *low = 0; size_t size = 0; char here;
	int bad = pthread_getattr_np(pthread_self(), &a) || pthread_attr_getstack(&a, &low, &size);
	SAY("%s's stack: %d, holds a variable %d, of a true size %d\n", (char *)name, bad, &here >= (char *)low && &here < (char *)low + size, size >= 256 << 10);
	seven++; return 0;
}
/* The time that a program computes, beside a thread that waits for it, and while both wait. */
static long used(void) { struct timespec t; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t); return t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static long passed(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static pthread_mutex_t gate = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t news = PTHREAD_COND_INITIALIZER; static int over;
static void *waits_at_gate(void *p) { pthread_mutex_lock(&gate); while (!over) pthread_cond_wait(&news, &gate); pthread_mutex_unlock(&gate); return p; }
static void computing(void)
{
	pthread_t t; pthread_create(&t, 0, waits_at_gate, 0); ms(20); long a = used(), from = passed(); while (passed() - from < 200) { } SAY("beside a thread that waits: %d\n", used() - a >= 120);
	struct timespec until; clock_gettime(CLOCK_REALTIME, &until); until.tv_nsec += 300000000; if (until.tv_nsec >= 1000000000) { until.tv_sec++; until.tv_nsec -= 1000000000; }
	a = used(); pthread_mutex_lock(&gate); while (pthread_cond_timedwait(&news, &gate, &until) != ETIMEDOUT) { } over = 1; pthread_cond_broadcast(&news); pthread_mutex_unlock(&gate); pthread_join(t, 0); SAY("while all wait: %d\n", used() - a <= 100);
}
int main(int argc, char **argv)
{
	pthread_t t; int n = 0; void *r;
	if (argc > 1) { pthread_create(&t, 0, nothing, 0); pthread_join(t, 0); pause(); return 1; }
	sem_init(&started, 0, 0); sem_init(&never, 0, 0); if (pipe(pipes)) return 1;
	own(0); pthread_create(&t, 0, own, 0); pthread_join(t, 0); pthread_create(&t, 0, own, 0); pthread_join(t, 0);
	computing();
	stack_of("main"); pthread_attr_t apart; pthread_attr_init(&apart); pthread_attr_setstacksize(&apart, 512 << 10);
	pthread_create(&t, &apart, stack_of, "a thread"); pthread_join(t, 0);
	/* Nobody waits for the end of this one. Our variables are still ours. */
	n = seven; pthread_attr_setdetachstate(&apart, PTHREAD_CREATE_DETACHED); pthread_create(&t, &apart, stack_of, "a thread left alone"); ms(100); SAY("ours: %d\n", seven == n);
	stack_t s1 = { .ss_sp = other_stack, .ss_size = sizeof other_stack }; struct sigaction a1 = { .sa_handler = on_other, .sa_flags = SA_ONSTACK };
	SAY("another stack: %d\n", sigaltstack(&s1, 0)); sigaction(SIGWINCH, &a1, 0); raise(SIGWINCH);
	/* What a thread blocks is its own affair. */
	pthread_create(&t, 0, nothing, 0); pthread_join(t, 0);
	SAY("after a thread: %d %d\n", blocks(SIGTERM), blocks(SIGUSR1));
	block(SIG_BLOCK, SIGUSR2); pthread_create(&t, 0, masks, &n); pthread_join(t, 0); block(SIG_UNBLOCK, SIGUSR2);
	SAY("inherited, own: %d; ours: %d\n", n, blocks(SIGTERM));
	on(SIGUSR1, 0); raise(SIGUSR1); SAY("raise: %d %d\n", count, !!pthread_equal(seen, pthread_self()));

	at_thread(in_read, "in read"); at_thread(in_sleep, "in sleep"); at_thread(in_sem, "in sem");
	/* A call that goes on. */
	on(SIGUSR1, SA_RESTART); pthread_create(&t, 0, in_read, 0); sem_wait(&started); ms(30); pthread_kill(t, SIGUSR1); ms(30); if (write(pipes[1], "x", 1) != 1) return 1; pthread_join(t, 0);
	SAY("kill nobody: %d, no signal: %d, bad: %d\n", pthread_kill(pthread_self(), 0), kill(getpid(), 0), pthread_kill(pthread_self(), 999) == EINVAL);

	for (n = 0; n < 5; n++) { pthread_create(&t, 0, cancelled, &n); sem_wait(&started); ms(30); int c = pthread_cancel(t); pthread_join(t, &r); SAY("cancel %d: %d\n", c, r == PTHREAD_CANCELED); }

	/* A signal for the process: one thread waits for it, or the only one that does not block it gets it. */
	block(SIG_BLOCK, SIGHUP); n = 0; pthread_create(&t, 0, waits_for, &n); sem_wait(&started); ms(30); kill(getpid(), SIGHUP); pthread_join(t, 0); SAY("waited for: %d\n", n);
	on(SIGUSR2, 0); block(SIG_BLOCK, SIGUSR2); count = 0; pthread_create(&t, 0, takes, 0); sem_wait(&started); ms(30); kill(getpid(), SIGUSR2); pthread_join(t, 0); SAY("the other takes it: %d %d\n", count, !!pthread_equal(seen, t));
	pthread_kill(pthread_self(), SIGUSR2); sigset_t s; sigpending(&s); SAY("pending: %d, ran %d\n", sigismember(&s, SIGUSR2), count); block(SIG_UNBLOCK, SIGUSR2); SAY("then ran %d\n", count);
	SAY("everyone: %d\n", setgid(getgid()));

	pthread_mutexattr_t a; pthread_mutex_t m;
	for (int pi = 0; pi < 2; pi++) {
		pthread_mutexattr_init(&a); SAY("robust %d", pthread_mutexattr_setrobust(&a, PTHREAD_MUTEX_ROBUST)); SAY(" protocol %d\n", pthread_mutexattr_setprotocol(&a, pi ? PTHREAD_PRIO_INHERIT : PTHREAD_PRIO_NONE)); pthread_mutex_init(&m, &a);
		pthread_create(&t, 0, dies, &m); pthread_join(t, 0);
		int e = pthread_mutex_lock(&m); SAY("owner died: %d", e == EOWNERDEAD); if (e != EOWNERDEAD) return 1;
		int k = pthread_mutex_consistent(&m), u = pthread_mutex_unlock(&m), l = pthread_mutex_lock(&m); SAY(", mended %d %d %d", k, u, l); SAY(", unlock %d\n", pthread_mutex_unlock(&m)); pthread_mutex_destroy(&m);
	}
	children(); alarms();
	/* A program whose thread has come and gone can be ended from outside. */
	fflush(stdout);
	pid_t c = fork();
	if (!c) { execl(argv[0], argv[0], "idle", (char *)0); _exit(127); }
	ms(500); kill(c, SIGTERM); int st; waitpid(c, &st, 0); SAY("child: %d %d\n", WIFSIGNALED(st), WTERMSIG(st));
	return 0;
}
