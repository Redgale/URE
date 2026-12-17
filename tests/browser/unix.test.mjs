// What C programs from Unix expect of the system: signals with handlers, exec, descriptors, groups, terminal modes. The program is
// compiled inside URE.
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const C = String.raw`#include <errno.h>
#include <fcntl.h>
#include <setjmp.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>
extern char **environ;
static volatile sig_atomic_t seen[32];
static void note(int s) { seen[s]++; }
static sigjmp_buf out;
static void leave(int s) { siglongjmp(out, s); }
static void info(int s, siginfo_t *i, void *c) { (void)c; seen[s] = i->si_signo; }
static pid_t start(char *const argv[]) { pid_t p = 0; int e = posix_spawn(&p, argv[0], 0, 0, argv, environ); if (e) { errno = e; perror(argv[0]); exit(1); } return p; }
#define IS(x) do { if (!(x)) { printf("line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)
int main(int argc, char **argv) {
  char *me = argv[0], b[64]; int fds[2], s;
  if (argc > 1 && !strcmp(argv[1], "inherit")) { int n = read(atoi(argv[2]), b, sizeof b); int m = read(atoi(argv[3]), b + n, 4); printf("%.*s %d %d\n", n, b, m, errno == EBADF); return signal(SIGUSR2, SIG_DFL) == SIG_IGN ? 7 : 8; }
  if (argc > 1 && !strcmp(argv[1], "sleep")) { signal(SIGTERM, argc > 2 ? note : SIG_DFL); for (;;) if (pause() && seen[SIGTERM]) return 5; }
  if (argc > 1 && !strcmp(argv[1], "spin")) { signal(SIGINT, note); puts("spinning"); fflush(stdout); while (!seen[SIGINT]) ure_poll_signals(); puts("stopped spinning"); return 0; }
  if (argc > 1 && !strcmp(argv[1], "keys")) { struct termios t, raw; IS(!tcgetattr(0, &t)); raw = t; raw.c_lflag &= ~(ICANON | ECHO); IS(!tcsetattr(0, TCSANOW, &raw)); puts("press"); fflush(stdout); char k; IS(read(0, &k, 1) == 1); tcsetattr(0, TCSANOW, &t); printf("got %c\n", k); struct winsize w; IS(!ioctl(0, TIOCGWINSZ, &w) && w.ws_col > 20); return 0; }
  if (argc > 1) { char *a[] = {me, argv[1], argv[2], argv[3], NULL}; execv(me, a); }
  /* Handlers, also for signals that end a wait. */
  signal(SIGUSR1, note); IS(!raise(SIGUSR1) && seen[SIGUSR1] == 1);
  struct sigaction a = {.sa_handler = note}; sigaction(SIGALRM, &a, 0); IS(!pipe(fds));
  struct itimerval t = {.it_value.tv_usec = 30000}; setitimer(ITIMER_REAL, &t, 0); IS(read(fds[0], b, 1) < 0 && errno == EINTR && seen[SIGALRM] == 1);
  if (!(s = sigsetjmp(out, 1))) { signal(SIGALRM, leave); setitimer(ITIMER_REAL, &t, 0); read(fds[0], b, 1); return 2; } IS(s == SIGALRM);
  if (!(s = sigsetjmp(out, 1))) { setitimer(ITIMER_REAL, &t, 0); pause(); return 2; } IS(s == SIGALRM);
  a.sa_flags = SA_SIGINFO; a.sa_sigaction = info; sigaction(SIGUSR2, &a, 0); raise(SIGUSR2); IS(seen[SIGUSR2] == SIGUSR2);
  sigset_t m; sigemptyset(&m); sigaddset(&m, SIGUSR1); sigprocmask(SIG_BLOCK, &m, 0); raise(SIGUSR1); IS(seen[SIGUSR1] == 1); sigprocmask(SIG_UNBLOCK, &m, 0); IS(seen[SIGUSR1] == 2);
  signal(SIGPIPE, SIG_IGN); int dead[2]; pipe(dead); close(dead[0]); IS(write(dead[1], "x", 1) < 0 && errno == EPIPE);
  /* Children */
  signal(SIGCHLD, note); char *nap[] = {me, "sleep", NULL}, *careful[] = {me, "sleep", "x", NULL}; pid_t p = start(nap); IS(waitpid(p, &s, WNOHANG) == 0); kill(p, SIGTERM); IS(waitpid(p, &s, 0) == p && WIFSIGNALED(s) && WTERMSIG(s) == SIGTERM); IS(seen[SIGCHLD] == 1 && waitpid(-1, &s, 0) < 0 && errno == ECHILD);
  p = start(careful); usleep(300000); kill(p, SIGTERM); IS(wait(&s) == p && WIFEXITED(s) && WEXITSTATUS(s) == 5);
  p = start(nap); kill(p, SIGSTOP); IS(waitpid(p, &s, WUNTRACED) == p && WIFSTOPPED(s) && WSTOPSIG(s) == SIGSTOP); kill(p, SIGCONT); IS(waitpid(p, &s, WCONTINUED) == p && WIFCONTINUED(s)); IS(!setpgid(p, 0) && getpgid(p) == p && getpgrp() != p); killpg(p, SIGKILL); wait(&s); IS(WTERMSIG(s) == SIGKILL);
  /* Files */
  struct stat st; IS(!stat("/dev/null", &st) && S_ISCHR(st.st_mode)); IS(!fstat(fds[0], &st) && S_ISFIFO(st.st_mode)); IS(!stat(".", &st) && st.st_mode == (S_IFDIR | 0755) && st.st_uid == getuid());
  { int n = open("/dev/null", O_CLOEXEC); IS(n >= 0 && read(n, b, 1) == 0); close(n); }
  { mkdir("dir", 0755); int d = open("dir", O_DIRECTORY), up = openat(d, "..", O_DIRECTORY); struct stat a, c; IS(d >= 0 && up >= 0 && !fstat(up, &a) && !fstatat(d, "..", &c, 0) && a.st_ino == c.st_ino && c.st_mode == (S_IFDIR | 0755) && c.st_uid == getuid());
    IS(!fstatat(d, "/dev/null", &c, 0) && S_ISCHR(c.st_mode)); int n = openat(d, "/dev/null", O_RDONLY); IS(n >= 0); close(n); close(up); close(d); rmdir("dir"); }
  FILE *f = fopen("plain", "w"); fputs("text", f); fclose(f); IS(access("plain", R_OK) == 0 && access("plain", X_OK) < 0 && errno == EACCES && access(me, X_OK) == 0);
  /* Another program in this one's place, with some of its descriptors. */
  int kept = fcntl(fds[0], F_DUPFD, 20); IS(kept == 20 && fcntl(kept, F_GETFD) == 0 && !fcntl(fds[0], F_SETFD, FD_CLOEXEC) && fcntl(fds[0], F_GETFD) == FD_CLOEXEC); write(fds[1], "handed over", 11); signal(SIGUSR2, SIG_IGN);
  char was[12]; sprintf(was, "%d", fds[0]); execl("/nowhere", "x", NULL); IS(errno == ENOENT); fflush(stdout); execl(me, me, "inherit", "20", was, NULL); return 3;
}
`;

const MORE = String.raw`#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
extern char **environ;
static void nothing(int s) { (void)s; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
#define IS(x) do { if (!(x)) { printf("line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)
static int run(char *const argv[], posix_spawn_file_actions_t *a) { pid_t p; int s, e = posix_spawn(&p, argv[0], a, 0, argv, environ); if (e) return -e; waitpid(p, &s, 0); return WEXITSTATUS(s); }
int main(int argc, char **argv) {
  if (argc > 2 && !strcmp(argv[1], "open")) return fcntl(atoi(argv[2]), F_GETFD) >= 0;
  if (argc > 1 && !strcmp(argv[1], "lock")) { int f = open("lock", O_RDWR); struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 5, .l_len = 1}; if (fcntl(f, F_SETLK, &l) == 0) return 1; if (errno != EAGAIN) return 2; IS(!fcntl(f, F_GETLK, &l)); return l.l_type == F_WRLCK && l.l_pid == getppid() && l.l_start == 0 && l.l_len == 10 && flock(f, LOCK_EX | LOCK_NB) < 0 && errno == EWOULDBLOCK ? 3 : 4; }
  /* Sleeping, undisturbed and not, for a time and until one. */
  struct sigaction act = {.sa_handler = nothing}; sigaction(SIGALRM, &act, 0); struct itimerval soon = {.it_value.tv_usec = 50000}; struct timespec t = {1, 0}, left; double start = now();
  IS(!setitimer(ITIMER_REAL, &soon, 0)); IS(nanosleep(&t, &left) < 0 && errno == EINTR); IS(now() - start < .6 && left.tv_sec == 0 && left.tv_nsec > 400000000);
  start = now(); t = (struct timespec){0, 30000000}; IS(!nanosleep(&t, &left) && now() - start >= .029); clock_gettime(CLOCK_MONOTONIC, &t); t.tv_nsec += 30000000; if (t.tv_nsec >= 1000000000) t.tv_sec++, t.tv_nsec -= 1000000000;
  start = now(); IS(!clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &t, 0) && now() - start >= .028 && now() - start < .3); t = (struct timespec){0, 1000000000}; IS(nanosleep(&t, 0) < 0 && errno == EINVAL);
  /* What a program started with posix_spawn finds open. */
  int p[2], q[2]; char n[12], *ask[] = {argv[0], "open", n, 0}; posix_spawn_file_actions_t a; IS(!pipe(p)); IS(!pipe2(q, O_CLOEXEC));
  sprintf(n, "%d", p[0]); IS(run(ask, 0) == 1); sprintf(n, "%d", q[0]); IS(run(ask, 0) == 0); posix_spawn_file_actions_init(&a); posix_spawn_file_actions_adddup2(&a, q[0], q[0]); IS(run(ask, &a) == 1); posix_spawn_file_actions_addclosefrom_np(&a, 3); IS(run(ask, &a) == 0);
  /* Locks, seen from another process. */
  int f = open("lock", O_RDWR | O_CREAT, 0644); struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 10}; IS(!fcntl(f, F_SETLK, &l)); IS(!flock(f, LOCK_SH)); char *lock[] = {argv[0], "lock", 0}; IS(run(lock, 0) == 3); l.l_type = F_UNLCK; IS(!fcntl(f, F_SETLK, &l)); IS(run(lock, 0) == 1);
  puts("all right"); return 0;
}
`;
for (const build of ['st', 'mt']) describe(`Unix programs (${build})`, () => {
  let o, page, folder;
  before(async () => { folder = tempFolder(); o = await boot({ build, folder, packages: true }); page = o.page; await terminal(page); fs.writeFileSync(path.join(folder, 'home/user/u.c'), C); assert.equal(await sh(page, 'cc -O1 -Wall u.c -o u', 60000), ''); });
  after(() => o?.close());
  test('sleeps, locks and what programs inherit', async () => { fs.writeFileSync(path.join(folder, 'home/user/more.c'), MORE); assert.equal(await sh(page, 'cc more.c -o more && ./more', 30000), 'all right'); });
  test('signals, children, descriptors and exec', async () => assert.equal(await sh(page, './u; echo $?', 30000), 'handed over -1 1\n7'));
  test('a program that computes hears about Ctrl-C', async () => { await page.keyboard.type('./u spin\n'); await until(async () => /^spinning/m.test(await screen(page)), 'it started'); await page.keyboard.press('Control+c'); await until(async () => /stopped spinning/.test(await screen(page)), 'the handler'); });
  test('single keys', async () => { await page.keyboard.type('./u keys\n'); await until(async () => /^press/m.test(await screen(page)), 'it waits'); await page.keyboard.press('k'); await until(async () => /^got k/m.test(await screen(page)), 'the key'); });
});
