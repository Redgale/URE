/* Children that go on beside their parent, from where `fork` was called. Prints the same on Linux and in URE, where such a program is
   prepared for it (ADR 0047). */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#define SAY(...) (printf(__VA_ARGS__), fflush(stdout))
static int value = 1; static _Thread_local int own = 5; static jmp_buf out;
static int ended(pid_t p) { int s; if (waitpid(p, &s, 0) != p) return -errno; return WIFEXITED(s) ? WEXITSTATUS(s) : 1000 + WTERMSIG(s); }
/* Both processes return from here. */
__attribute__((noinline)) static pid_t split(void) { return fork(); }
static int deep(int n) { volatile char room[200]; room[0] = n; int r = n ? deep(n - 1) : (int) split(); return room[0] == (char) n ? r : -1; }
static volatile sig_atomic_t got; static void note(int s) { got = s; }
static void bye(void) { SAY("at exit of %s\n", value == 1 ? "the parent" : "a child"); }
static void before(void) { SAY("prepare\n"); } static void in_parent(void) { own++; } static void in_child(void) { own += 100; }

/* Of a program with threads, the child has only the one that called fork; that one is then its first and last thread. */
static pthread_mutex_t held = PTHREAD_MUTEX_INITIALIZER; static __thread int mine = 1;
static void *waits(void *p) { pthread_mutex_lock(&held); pthread_mutex_unlock(&held); return 0; }
static void *adds(void *p) { ++*(int *) p; return p; }
static void *splits(void *p) {
  char on_stack[32]; strcpy(on_stack, "kept"); mine = 5; pid_t c = split();
  if (!c) { int n = 0; pthread_t t; if (pthread_create(&t, 0, adds, &n) || pthread_join(t, 0)) _exit(1); mine++; _exit(n == 1 && mine == 6 && !strcmp(on_stack, "kept") && gettid() == getpid() ? 21 : 2); }
  *(int *) p = ended(c); mine++; if (!(c = fork())) return 0; /* The last thread's end is the program's. */
  ((int *) p)[1] = ended(c); ((int *) p)[2] = mine; return p;
}
/* A thread forks, a thread of its child forks again, and so on. What the program had in its variables, on the heap and on main's stack is there each time. */
static int depth = 100; static char *on_heap; static int *of_main;
static void *deeper(void *p) {
  int mine = depth; if (mine == 103) return 0;
  pid_t c = fork(); if (!c) { pthread_t t; depth++; if (strcmp(on_heap, "kept") || *of_main != 77 || pthread_create(&t, 0, deeper, 0) || pthread_join(t, 0)) _exit(1); _exit(mine); }
  SAY("depth %d: %d\n", mine, ended(c)); return 0;
}
static void threads(void) {
  pthread_t w, t; pid_t p; int r[3] = { 0 }; void *back = 0; pthread_mutex_lock(&held); pthread_create(&w, 0, waits, 0); usleep(20000);
  if (!(p = fork())) { int n = 0; for (int i = 0; i < 3; i++) if (pthread_create(&t, 0, adds, &n) || pthread_join(t, 0)) _exit(1); free(malloc(100000)); _exit(20 + n); }
  SAY("beside a thread: %d\n", ended(p));
  { int here = 77; of_main = &here; on_heap = strdup("kept"); pthread_create(&t, 0, deeper, 0); pthread_join(t, 0); }
  if (!(p = fork())) pthread_exit(0);
  SAY("the child's only thread ended: %d\n", ended(p));
  /* Nobody is left in the child who would take a signal that this thread blocks. */
  sigset_t s, before; sigemptyset(&s); sigaddset(&s, SIGUSR1); pthread_sigmask(SIG_BLOCK, &s, &before);
  if (!(p = fork())) { got = 0; kill(getpid(), SIGUSR1); getppid(); sigemptyset(&s); sigpending(&s); int waits = sigismember(&s, SIGUSR1); pthread_sigmask(SIG_SETMASK, &before, 0); _exit(waits * 10 + (got == SIGUSR1)); }
  pthread_sigmask(SIG_SETMASK, &before, 0); SAY("a blocked signal waits, then comes: %d\n", ended(p));
  pthread_create(&t, 0, splits, r); pthread_join(t, &back); SAY("from a thread: %d %d %d %d, here %d\n", r[0], r[1], r[2], back == r, mine);
  pthread_mutex_unlock(&held); SAY("the other thread: %d\n", pthread_join(w, 0));
}

/* A child hears of its parent's end, and its own children do not. */
static void orphaned(void) {
  int tells[2], none; char how = 0, more = 0; pipe(tells); pid_t p;
  if (!(p = fork())) {
    signal(SIGUSR1, note); prctl(PR_SET_PDEATHSIG, SIGUSR1); pid_t parent = getpid();
    if (!fork()) { prctl(PR_GET_PDEATHSIG, &none); how = none ? 'i' : 'n'; prctl(PR_SET_PDEATHSIG, SIGUSR1); write(tells[1], &how, 1); while (getppid() == parent && !got) usleep(5000); for (int i = 0; i < 100 && !got; i++) usleep(10000); how = got == SIGUSR1 ? 'y' : 'n'; write(tells[1], &how, 1); _exit(0); }
    read(tells[0], &how, 1); _exit(how);
  }
  int s = ended(p); close(tells[1]); read(tells[0], &more, 1); SAY("the signal at the parent's end: inherited %c, came %c\n", s, more); close(tells[0]);
}
int main(void) {
  pid_t p; char b[64]; int down[2], up[2];
  orphaned();
  if (!(p = split())) { value = 2; exit(3); }
  SAY("returned from a function: %d, value %d\n", ended(p), value);
  if (!(p = deep(50))) { value = 9; exit(4); }
  SAY("from deep inside: %d\n", ended(p));

  /* They talk, so neither can wait until the other has ended. */
  pipe(down); pipe(up);
  if (!(p = fork())) {
    close(down[1]); close(up[0]); ssize_t n;
    while ((n = read(down[0], b, sizeof b)) > 0) { for (int i = 0; i < n; i++) if (b[i] >= 'a') b[i] -= 32; write(up[1], b, n); }
    _exit(5);
  }
  close(down[0]); close(up[1]);
  for (int i = 0; i < 3; i++) { int n = sprintf(b, "message %d", i); write(down[1], b, n); n = read(up[0], b, sizeof b); SAY("answer: %.*s\n", n, b); }
  close(down[1]); SAY("it ended: %d\n", ended(p));

  if (!setjmp(out)) { if (!(p = fork())) longjmp(out, 1); SAY("jumped: %d\n", ended(p)); } else _exit(6);

  /* Children of children, all at once. */
  pid_t all[4]; int sum = 0;
  for (int i = 0; i < 4; i++) if (!(all[i] = fork())) { pid_t q = fork(); if (!q) _exit(i); _exit(10 + ended(q)); }
  for (int i = 0; i < 4; i++) sum += ended(all[i]);
  SAY("eight children: %d\n", sum);

  /* What belongs to a process, each has for itself. */
  signal(SIGUSR1, note); own = 7; pipe(up);
  if (!(p = fork())) { own++; kill(getpid(), SIGUSR1); getppid(); _exit(own == 8 && got == SIGUSR1 && gettid() == getpid() ? 0 : 1); }
  SAY("own variables, signals and number: %d, %d, %d\n", ended(p), own, (int) got);
  int s = socket(AF_INET, SOCK_STREAM, 0), v = 1; socklen_t l = sizeof v; setsockopt(s, SOL_SOCKET, SO_KEEPALIVE, &v, l); v = 0;
  if (!(p = fork())) { getsockopt(s, SOL_SOCKET, SO_KEEPALIVE, &v, &l); _exit(v); }
  SAY("a socket keeps its options: %d\n", ended(p));
  mkdir("some", 0755); for (int i = 0; i < 200; i++) { sprintf(b, "some/a-file-with-a-long-name-%03d", i); fclose(fopen(b, "w")); }
  DIR *d = opendir("some"); int n = 0; for (; n < 90 && readdir(d); n++) {}
  fflush(stdout); if (!(p = fork())) { while (readdir(d)) n++; _exit(n == 202 ? 0 : 1); }
  SAY("half of a folder was read: %d\n", ended(p));

  pthread_atfork(before, in_parent, in_child); if (!(p = fork())) _exit(own); int r = ended(p); SAY("handlers: %d %d\n", r, own);
  FILE *f = popen("echo a program; exit 2", "r"); fgets(b, sizeof b, f); int e = pclose(f); SAY("%s%d\n", b, WEXITSTATUS(e));
  /* An orphan gets another parent. */
  pipe(up); if (!(p = fork())) { pid_t me = getpid(); if (!fork()) { for (int i = 0; i < 200 && getppid() == me; i++) usleep(10000); int new = getppid() != me; write(up[1], &new, sizeof new); _exit(0); } _exit(0); }
  ended(p); v = 0; read(up[0], &v, sizeof v); SAY("another parent: %d\n", v);
  /* A session of its own, as daemons want it: leader of a session and a group, without a terminal. */
  pipe(up); pipe(down); if (!(p = fork())) {
    pid_t me = getpid(), sid = setsid(); int fine = (sid == me) + 2 * (getsid(0) == me) + 4 * (getpgrp() == me) + 8 * (setsid() == -1 && errno == EPERM) + 16 * (open("/dev/tty", O_RDWR) == -1 && errno == ENXIO) + 32 * (setpgid(0, 0) == -1 && errno == EPERM) + 64 * (getsid(getppid()) != me);
    if (!fork()) _exit(getsid(0) == me && getpgrp() == me ? 0 : 1); wait(&v); fine += 128 * (v == 0);
    write(up[1], &fine, sizeof fine); read(down[0], b, 1); _exit(0);
  }
  read(up[0], &v, sizeof v); int seen = (getsid(p) == p) + 2 * (getpgid(p) == p) + 4 * (getsid(0) != p) + 8 * (getpgid(getppid()) > 0) + 16 * (kill(p, 0) == 0); write(down[1], "x", 1);
  ended(p); SAY("a session: %d, seen from outside: %d, gone: %d\n", v, seen, getsid(p) == -1 && errno == ESRCH);
  threads();
  atexit(bye); fflush(stdout); if (!(p = fork())) { value = 2; return 8; }
  SAY("returned from main: %d\n", ended(p));
  return 0;
}
