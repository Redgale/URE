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
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/prctl.h>
#include <sys/sysinfo.h>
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
  if (argc > 1 && !strcmp(argv[1], "env")) { char here[99]; return environ[0] ? 1 : strcmp(getcwd(here, 99), argv[2]) ? 2 : 0; }
  /* Sleeping, undisturbed and not, for a time and until one. */
  struct sigaction act = {.sa_handler = nothing}; sigaction(SIGALRM, &act, 0); struct itimerval soon = {.it_value.tv_usec = 50000}; struct timespec t = {1, 0}, left; double start = now();
  IS(!setitimer(ITIMER_REAL, &soon, 0)); IS(nanosleep(&t, &left) < 0 && errno == EINTR); IS(now() - start < .6 && left.tv_sec == 0 && left.tv_nsec > 400000000);
  /* Scheduling as Linux gives it to a user without privileges: the ordinary kind is what there is, and real time is refused. */
  struct sched_param sp = {0}; int policy;
  IS(sched_get_priority_min(SCHED_OTHER) == 0 && sched_get_priority_max(SCHED_OTHER) == 0 && sched_get_priority_min(SCHED_RR) == 1 && sched_get_priority_max(SCHED_FIFO) == 99 && sched_get_priority_max(42) == -1 && errno == EINVAL);
  IS(sched_getscheduler(0) == SCHED_OTHER && !sched_setscheduler(0, SCHED_OTHER | SCHED_RESET_ON_FORK, &sp) && !sched_getparam(0, &sp) && sp.sched_priority == 0);
  sp.sched_priority = 10; IS(sched_setscheduler(0, SCHED_RR, &sp) == -1 && errno == EPERM);
  IS(!pthread_getschedparam(pthread_self(), &policy, &sp) && policy == SCHED_OTHER && sp.sched_priority == 0); sp.sched_priority = 5; IS(pthread_setschedparam(pthread_self(), SCHED_FIFO, &sp) == EPERM);
  /* The thread's name, as prctl sets it: at most 15 characters. */
  char nm[16]; IS(!prctl(PR_SET_NAME, "a name longer than fifteen") && !prctl(PR_GET_NAME, nm) && !strcmp(nm, "a name longer t") && prctl(12345) == -1 && errno == EINVAL);
  /* How much memory there is, multiplied out as programs do in a long (WebKit's ramSize): 4 GiB less a page, so that it fits. */
  struct sysinfo si; IS(!sysinfo(&si) && si.totalram * si.mem_unit == 4294901760UL && si.freeram * si.mem_unit < si.totalram * si.mem_unit);
  IS(sysconf(_SC_PHYS_PAGES) * sysconf(_SC_PAGESIZE) == 4294901760UL && sysconf(_SC_AVPHYS_PAGES) < sysconf(_SC_PHYS_PAGES));
  /* Linux's coarse clocks, as other programs ask for them. */
  struct timespec c, r; IS(!clock_gettime(CLOCK_MONOTONIC_COARSE, &c) && !clock_gettime(CLOCK_REALTIME_COARSE, &r) && r.tv_sec > 1700000000 && c.tv_sec + c.tv_nsec / 1e9 <= now());
  start = now(); t = (struct timespec){0, 30000000}; IS(!nanosleep(&t, &left) && now() - start >= .029); clock_gettime(CLOCK_MONOTONIC, &t); t.tv_nsec += 30000000; if (t.tv_nsec >= 1000000000) t.tv_sec++, t.tv_nsec -= 1000000000;
  start = now(); IS(!clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &t, 0) && now() - start >= .028 && now() - start < .3); t = (struct timespec){0, 1000000000}; IS(nanosleep(&t, 0) < 0 && errno == EINVAL);
  /* What a program started with posix_spawn finds open. */
  int p[2], q[2]; char n[12], *ask[] = {argv[0], "open", n, 0}; posix_spawn_file_actions_t a; IS(!pipe(p)); IS(!pipe2(q, O_CLOEXEC));
  sprintf(n, "%d", p[0]); IS(run(ask, 0) == 1); sprintf(n, "%d", q[0]); IS(run(ask, 0) == 0); posix_spawn_file_actions_init(&a); posix_spawn_file_actions_adddup2(&a, q[0], q[0]); IS(run(ask, &a) == 1); posix_spawn_file_actions_addclosefrom_np(&a, 3); IS(run(ask, &a) == 0);
  /* Locks, seen from another process. */
  int f = open("lock", O_RDWR | O_CREAT, 0644); struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 10}; IS(!fcntl(f, F_SETLK, &l)); IS(!flock(f, LOCK_SH)); char *lock[] = {argv[0], "lock", 0}; IS(run(lock, 0) == 3); l.l_type = F_UNLCK; IS(!fcntl(f, F_SETLK, &l)); IS(run(lock, 0) == 1);
  /* A program gets the environment it was given and nothing else, and still starts in the right folder. */
  char here[99], *empty[] = {0}, **all = environ, *env[] = {argv[0], "env", getcwd(here, 99), 0}; environ = empty; int e = run(env, 0); environ = all; IS(e == 0); IS(sysconf(_SC_OPEN_MAX) == 1024);
  puts("all right"); return 0;
}
`;
const LOCAL = String.raw`#include <errno.h>
#include <fcntl.h>
#include <net/if.h>
#include <netdb.h>
#include <netinet/in.h>
#include <poll.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>
extern char **environ;
#define IS(x) do { if (!(x)) { printf("line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)
static int talk(const char *host, const char *port) {
  struct addrinfo h = {.ai_socktype = SOCK_STREAM}, *a; char b[32] = ""; IS(!getaddrinfo(host, port, &h, &a)); int s = socket(a->ai_family, a->ai_socktype, a->ai_protocol); IS(s >= 0); IS(!connect(s, a->ai_addr, a->ai_addrlen)); freeaddrinfo(a);
  IS(send(s, "question", 8, 0) == 8); IS(!shutdown(s, SHUT_WR)); IS(recv(s, b, 6, MSG_WAITALL) == 6 && !strcmp(b, "answer") && recv(s, b, 1, 0) == 0); return 7;
}
int main(int argc, char **argv) {
  if (argc > 1) return talk("localhost", argv[1]);
  char b[64] = ""; int p[2], s, c;
  IS(!socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, p) && fcntl(p[0], F_GETFD) == FD_CLOEXEC); IS(recv(p[0], b, 9, MSG_DONTWAIT) < 0 && errno == EAGAIN); IS(write(p[1], "to and fro", 10) == 10); IS(recv(p[0], b, 2, MSG_PEEK) == 2 && read(p[0], b, 64) == 10 && !strcmp(b, "to and fro")); close(p[1]); IS(read(p[0], b, 1) == 0); IS(send(p[0], "x", 1, MSG_NOSIGNAL) < 0 && errno == EPIPE);
  /* A server and a client in two programs. */
  struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; socklen_t n = sizeof a; int l = socket(AF_INET, SOCK_STREAM, 0), one = 1; IS(!setsockopt(l, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one)); IS(!bind(l, (void *)&a, n) && !listen(l, 5) && !getsockname(l, (void *)&a, &n) && a.sin_port); sprintf(b, "%d", ntohs(a.sin_port));
  char *me[] = {argv[0], b, 0}; pid_t pid; IS(!posix_spawn(&pid, argv[0], 0, 0, me, environ)); struct pollfd w = {l, POLLIN, 0}; IS(poll(&w, 1, 5000) == 1 && w.revents == POLLIN); struct sockaddr_in from; n = sizeof from; IS((c = accept(l, (void *)&from, &n)) >= 0 && from.sin_family == AF_INET && from.sin_addr.s_addr == htonl(INADDR_LOOPBACK) && from.sin_port);
  size_t have = 0; for (ssize_t r; (r = recv(c, b + have, 64 - have, 0)) > 0;) have += r; IS(have == 8 && !memcmp(b, "question", 8)); IS(send(c, "answer", 6, 0) == 6); close(c); IS(waitpid(pid, &s, 0) == pid && WEXITSTATUS(s) == 7);
  IS(bind(socket(AF_INET, SOCK_STREAM, 0), (void *)&a, sizeof a) < 0 && errno == EADDRINUSE); close(l); IS(connect(socket(AF_INET, SOCK_STREAM, 0), (void *)&a, sizeof a) < 0 && errno == ECONNREFUSED);
  struct sockaddr_un u = {.sun_family = AF_UNIX, .sun_path = "here.sock"}; l = socket(AF_UNIX, SOCK_STREAM, 0); IS(!bind(l, (void *)&u, sizeof u) && !listen(l, 1) && !access("here.sock", F_OK)); c = socket(AF_UNIX, SOCK_STREAM, 0); IS(!connect(c, (void *)&u, sizeof u)); close(l); close(c); IS(connect(socket(AF_UNIX, SOCK_STREAM, 0), (void *)&u, sizeof u) < 0 && errno == ECONNREFUSED); unlink("here.sock");
  /* Datagrams, whole and apart. */
  int d = socket(AF_INET, SOCK_DGRAM, 0), e = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, IPPROTO_UDP), ty; struct sockaddr_in da = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}, src; n = sizeof da;
  IS(d >= 0 && e >= 0 && !bind(d, (void *)&da, n) && !getsockname(d, (void *)&da, &n) && da.sin_port); n = sizeof ty; IS(!getsockopt(d, SOL_SOCKET, SO_TYPE, &ty, &n) && ty == SOCK_DGRAM); IS(recv(e, b, 9, 0) < 0 && errno == EAGAIN);
  IS(sendto(e, "first", 5, 0, (void *)&da, sizeof da) == 5 && sendto(e, "second", 6, MSG_NOSIGNAL, (void *)&da, sizeof da) == 6); n = sizeof src; IS(recvfrom(d, b, 3, 0, (void *)&src, &n) == 3 && !memcmp(b, "fir", 3) && n == sizeof src && src.sin_family == AF_INET && src.sin_addr.s_addr == htonl(INADDR_LOOPBACK) && src.sin_port);
  IS(!connect(d, (void *)&src, sizeof src) && read(d, b, 64) == 6 && !memcmp(b, "second", 6) && write(d, "reply", 5) == 5); w = (struct pollfd){e, POLLIN, 0}; IS(poll(&w, 1, 1000) == 1 && recv(e, b, 64, 0) == 5 && !memcmp(b, "reply", 5) && poll(&w, 1, 0) == 0); close(d); close(e);
  /* Its one network interface, the loopback. */
  char nm[IF_NAMESIZE]; struct if_nameindex *all = if_nameindex(); IS(if_nametoindex("lo") == 1 && !if_nametoindex("eth0") && if_indextoname(1, nm) == nm && !strcmp(nm, "lo") && !if_indextoname(2, nm) && errno == ENXIO); IS(all && all[0].if_index == 1 && !strcmp(all[0].if_name, "lo") && !all[1].if_index && !all[1].if_name); if_freenameindex(all);
  /* The world outside. */
  a.sin_addr.s_addr = htonl(0x08080808); IS(connect(socket(AF_INET, SOCK_STREAM, 0), (void *)&a, sizeof a) < 0 && errno == ENETUNREACH); struct addrinfo *i; puts(gai_strerror(getaddrinfo("example.org", "http", 0, &i)));
  /* Files in memory. */
  int f = open("mapped", O_RDWR | O_CREAT | O_TRUNC, 0644); IS(write(f, "0123456789", 10) == 10); char *m = mmap(0, 10, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0), *o = mmap(0, 10, PROT_READ | PROT_WRITE, MAP_PRIVATE, f, 0); IS(m != MAP_FAILED && o != MAP_FAILED && !memcmp(m, "0123456789", 11)); m[0] = 'x'; o[1] = 'y'; m[10] = 'z';
  IS(!msync(m, 10, MS_SYNC) && pread(f, b, 64, 0) == 10 && !memcmp(b, "x123456789", 10)); m[2] = 'w'; close(f); IS(!munmap(m, 10) && !munmap(o, 10)); f = open("mapped", O_RDONLY); IS(read(f, b, 64) == 10 && !memcmp(b, "x1w3456789", 10)); IS(mmap(0, 10, PROT_WRITE, MAP_SHARED, f, 0) == MAP_FAILED && errno == EACCES); m = mmap(0, 100000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); IS(m != MAP_FAILED && !m[99999]); m[99999] = 1; m = mremap(m, 100000, 300000, MREMAP_MAYMOVE); IS(m != MAP_FAILED && m[99999] == 1 && !m[299999] && !munmap(m, 300000));
  f = memfd_create("x", MFD_CLOEXEC); IS(f >= 0 && !ftruncate(f, 5) && lseek(f, 0, SEEK_END) == 5 && fcntl(f, F_GETFD) == FD_CLOEXEC); close(f);
  f = open("mapped", O_RDWR); m = mmap(0, 10, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0); m[9] = '!'; puts("all right"); return 0;
}
`;
for (const build of ['st', 'mt']) describe(`Unix programs (${build})`, () => {
  let o, page, folder;
  before(async () => { folder = tempFolder(); o = await boot({ build, folder, packages: true }); page = o.page; await terminal(page); fs.writeFileSync(path.join(folder, 'home/user/u.c'), C); assert.equal(await sh(page, 'cc --target=wasm32-wasip1 -O1 -Wall u.c -o u', 180000), ''); });
  after(() => o?.close());
  test('sleeps, locks and what programs inherit', async () => { fs.writeFileSync(path.join(folder, 'home/user/more.c'), MORE); assert.equal(await sh(page, 'cc --target=wasm32-wasip1 more.c -o more && ./more', 30000), 'all right'); });
  test('local connections and files in memory', async () => {
    fs.writeFileSync(path.join(folder, 'home/user/local.c'), LOCAL); fs.writeFileSync(path.join(folder, 'home/user/local.sh'), 'cc --target=wasm32-wasip1 -Wall -D_GNU_SOURCE local.c -o local && ./local && cat mapped && echo\n'); assert.equal(await sh(page, '. ./local.sh', 30000), 'Temporary failure in name resolution\nall right\nx1w345678!');
  });
  test('limits hold for those started later', async () => {
    fs.writeFileSync(path.join(folder, 'home/user/limits.sh'), 'ulimit -n 64; ulimit -Sf 100\nbash -c "ulimit -Sn; ulimit -Hn; ulimit -f; ulimit -Hf; ulimit -n 65 2>/dev/null; echo \\$?"\n');
    assert.equal(await sh(page, 'bash limits.sh'), '64\n64\n100\nunlimited\n1');
  });
  test('signals, children, descriptors and exec', async () => assert.equal(await sh(page, './u; echo $?', 30000), 'handed over -1 1\n7'));
  test('a program that computes hears about Ctrl-C', async () => { await page.keyboard.type('./u spin\n'); await until(async () => /^spinning/m.test(await screen(page)), 'it started'); await page.keyboard.press('Control+c'); await until(async () => /stopped spinning/.test(await screen(page)), 'the handler'); });
  test('single keys', async () => { await page.keyboard.type('./u keys\n'); await until(async () => /^press/m.test(await screen(page)), 'it waits'); await page.keyboard.press('k'); await until(async () => /^got k/m.test(await screen(page)), 'the key'); });
});
