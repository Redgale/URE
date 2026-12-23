/* Children that go on beside their parent, from where `fork` was called. Prints the same on Linux and in URE, where such a program is
   prepared for it (ADR 0047). */
#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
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

int main(void) {
  pid_t p; char b[64]; int down[2], up[2];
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
  atexit(bye); fflush(stdout); if (!(p = fork())) { value = 2; return 8; }
  SAY("returned from main: %d\n", ended(p));
  return 0;
}
