/* Starting programs, waiting for them, signals and threads. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
extern char **environ;
#define SAY(...) (printf(__VA_ARGS__), fflush(stdout))

static int child(const char *what) {
  if (!strcmp(what, "exit")) return 7;
  if (!strcmp(what, "env")) { const char *v = getenv("GIVEN"); SAY("child: GIVEN=%s\n", v ? v : "(none)"); return 0; }
  if (!strcmp(what, "abort")) abort();
  if (!strcmp(what, "read")) { char b[32]; ssize_t n = read(0, b, sizeof b); SAY("child: read %zd: %.*s\n", n, (int) n, b); return 0; }
  if (!strcmp(what, "wait")) for (;;) pause();
  return 99;
}
static void ended(const char *what, int s) {
  if (WIFEXITED(s)) SAY("%s: exited %d\n", what, WEXITSTATUS(s));
  else if (WIFSIGNALED(s)) SAY("%s: ended by %s\n", what, strsignal(WTERMSIG(s)));
  else SAY("%s: status %x\n", what, s);
}
static pid_t start(char *self, char *what, char **env, posix_spawn_file_actions_t *a) {
  char *argv[] = { self, what, 0 }; pid_t p; int e = posix_spawn(&p, self, a, 0, argv, env);
  if (e) { SAY("spawn: %s\n", strerror(e)); exit(1); }
  return p;
}

static volatile sig_atomic_t got, from;
static void note(int s, siginfo_t *i, void *u) { got = s; from = i->si_pid == getpid(); }

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ready = PTHREAD_COND_INITIALIZER;
static int turns, total;
static __thread int own = 5;
static void *work(void *a) {
  own += (int) (long) a;
  for (int i = 0; i < 1000; i++) { pthread_mutex_lock(&lock); total++; pthread_mutex_unlock(&lock); }
  pthread_mutex_lock(&lock); turns++; pthread_cond_signal(&ready); pthread_mutex_unlock(&lock);
  return (void *) (long) own;
}

static void three(int n, siginfo_t *i, void *c) { (void)i; (void)c; SAY("three %d\n", n == SIGUSR2); }
static void bare(void) { SAY("none\n"); }
static int gives(int n) { SAY("gives %d\n", n == SIGUSR2); return n; }
int main(int argc, char **argv) {
  if (argc > 1) return child(argv[1]);
  int s; pid_t p;

  SAY("-- posix_spawn and wait\n");
  p = start(argv[0], "exit", environ, 0);
  SAY("waited: %d\n", waitpid(p, &s, 0) == p); ended("exit", s);
  int r = waitpid(p, &s, 0); SAY("again: %d %d\n", r, errno == ECHILD);
  char *env[] = { "GIVEN=a value", 0 };
  p = start(argv[0], "env", env, 0); waitpid(p, &s, 0); ended("env", s);
  p = start(argv[0], "abort", environ, 0); waitpid(p, &s, 0); ended("abort", s);
  char *none[] = { "/no/such/program", 0 };
  SAY("missing: %s\n", strerror(posix_spawn(&p, none[0], 0, 0, none, environ)));

  SAY("-- a pipe to a child\n");
  int fd[2]; if (pipe2(fd, O_CLOEXEC)) return 1;
  posix_spawn_file_actions_t a; posix_spawn_file_actions_init(&a); posix_spawn_file_actions_adddup2(&a, fd[0], 0);
  p = start(argv[0], "read", environ, &a); close(fd[0]);
  SAY("wrote %zd\n", write(fd[1], "hello", 5)); close(fd[1]);
  waitpid(p, &s, 0); ended("read", s);

  SAY("-- vfork\n");
  p = vfork();
  if (p == 0) { execl("/no/such/program", "x", (char *) 0); _exit(errno == ENOENT ? 42 : 43); }
  waitpid(p, &s, 0); ended("vfork", s);

  SAY("-- fork\n");
  static int mine = 1; char *heap = strcpy(malloc(16), "parent's"); int out[2]; if (pipe(out)) return 1;
  p = fork();
  if (p == 0) { mine = 2; strcpy(heap, "child's"); free(malloc(100000)); close(out[0]); dprintf(out[1], "%d %s %d", mine, heap, getppid() != getpid()); _exit(mine); }
  close(out[1]); char said[64] = ""; r = read(out[0], said, 63); close(out[0]); waitpid(p, &s, 0);
  ended("fork", s); SAY("child had %s; here %d %s\n", said, mine, heap); free(heap);
  p = fork();
  if (p == 0) { setenv("GIVEN", "by the child", 1); execl(argv[0], argv[0], "env", (char *) 0); _exit(1); }
  waitpid(p, &s, 0); ended("fork and exec", s); SAY("GIVEN here: %s\n", getenv("GIVEN") ? "yes" : "no");
  p = fork(); if (p == 0) { pid_t q = fork(); if (q == 0) _exit(5); waitpid(q, &s, 0); _exit(WEXITSTATUS(s) + 1); }
  waitpid(p, &s, 0); ended("a grandchild", s);

  SAY("-- system and popen\n");
  SAY("system: %d\n", WEXITSTATUS(system("exit 3")));
  FILE *f = popen("echo from the shell", "r"); char line[64] = ""; if (f) { fgets(line, sizeof line, f); SAY("popen: %s", line); SAY("pclose: %d\n", pclose(f)); }

  SAY("-- signals\n");
  /* Programs often install a handler of another type, which works on every processor's own calls. */
  struct sigaction odd = { .sa_sigaction = three }; sigaction(SIGUSR2, &odd, 0); raise(SIGUSR2);
  signal(SIGUSR2, (void (*)(int))bare); raise(SIGUSR2); signal(SIGUSR2, (void (*)(int))gives); raise(SIGUSR2);
  struct sigaction act = { .sa_sigaction = note, .sa_flags = SA_SIGINFO }; sigaction(SIGUSR1, &act, 0); sigaction(SIGALRM, &act, 0);
  raise(SIGUSR1); SAY("raise: %d, from here %d\n", got == SIGUSR1, from);
  sigset_t set, old, pend; sigemptyset(&set); sigaddset(&set, SIGUSR1); sigprocmask(SIG_BLOCK, &set, &old);
  got = 0; kill(getpid(), SIGUSR1); sigpending(&pend); SAY("blocked: got %d, pending %d\n", got, sigismember(&pend, SIGUSR1));
  sigprocmask(SIG_SETMASK, &old, 0); SAY("unblocked: %d\n", got == SIGUSR1);
  got = 0; alarm(1); struct timespec t = { 5, 0 }; r = nanosleep(&t, 0); SAY("alarm: %d %s, got %d\n", r, strerror(errno), got == SIGALRM);
  sigprocmask(SIG_BLOCK, &set, &old); siginfo_t info; raise(SIGUSR1); SAY("sigwait: %d", sigwaitinfo(&set, &info) == SIGUSR1); SAY(", from here %d, handler %d\n", info.si_pid == getpid(), got == SIGUSR1);
  struct timespec soon = { 0, 20000000 }; r = sigtimedwait(&set, &info, &soon); SAY("nothing came: %d %s\n", r, strerror(errno));
  sigset_t chld; sigemptyset(&chld); sigaddset(&chld, SIGCHLD); sigprocmask(SIG_BLOCK, &chld, 0);
  p = start(argv[0], "exit", environ, 0); r = sigwaitinfo(&chld, &info); SAY("SIGCHLD: %d %d, status %d\n", r == SIGCHLD, info.si_pid == p, info.si_status); waitpid(p, &s, 0); sigprocmask(SIG_SETMASK, &old, 0);
  p = start(argv[0], "wait", environ, 0); SAY("nohang: %d\n", waitpid(p, &s, WNOHANG)); kill(p, SIGTERM); waitpid(p, &s, 0); ended("wait", s);

  SAY("-- threads\n");
  pthread_t th[4]; long sum = 0; void *v;
  for (long i = 0; i < 4; i++) if (pthread_create(&th[i], 0, work, (void *) i)) { SAY("no thread\n"); return 1; }
  pthread_mutex_lock(&lock); while (turns < 4) pthread_cond_wait(&ready, &lock); pthread_mutex_unlock(&lock);
  for (int i = 0; i < 4; i++) { pthread_join(th[i], &v); sum += (long) v; }
  SAY("total %d, own variables %ld, here %d\n", total, sum, own);

  SAY("-- eventfd\n");
  int e = eventfd(3, EFD_NONBLOCK); uint64_t n = 4; write(e, &n, 8); struct pollfd pf = { e, POLLIN, 0 };
  SAY("poll %d\n", poll(&pf, 1, 0)); read(e, &n, 8); SAY("read %d\n", (int) n); r = read(e, &n, 8); SAY("empty: %d %s\n", r, strerror(errno));
  return 0;
}
