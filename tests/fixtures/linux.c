/* Interfaces of Linux's C library that URE adds. Must print the same on Linux and in URE. */
#define _GNU_SOURCE
#include <poll.h>
#include <sys/socket.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <malloc.h>
#include <mntent.h>
#include <pthread.h>
#include <sched.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/sendfile.h>
#include <sys/sysinfo.h>
#include <sys/times.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>
#define IS(x) do { if (!(x)) { printf("line %d: %s (errno %d)\n", __LINE__, #x, errno); exit(1); } } while (0)
extern char **environ;

static long ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000 + t.tv_nsec / 1000000; }
/* What epoll_wait found, in a fixed order: the kernel's order is its own. */
static void ready(int e, int timeout) {
  struct epoll_event out[8]; int n = epoll_wait(e, out, 8, timeout); printf("[");
  for (int i = 0; i < n; i++) for (int j = i + 1; j < n; j++) if (out[j].data.u64 < out[i].data.u64) { struct epoll_event t = out[i]; out[i] = out[j]; out[j] = t; }
  for (int i = 0; i < n; i++) printf("%s%llu:%s%s%s%s", i ? " " : "", (unsigned long long)out[i].data.u64, out[i].events & EPOLLIN ? "i" : "", out[i].events & EPOLLOUT ? "o" : "", out[i].events & EPOLLERR ? "e" : "", out[i].events & EPOLLHUP ? "h" : "");
  printf("] ");
}
static void epolls(void) {
  int p[2], q[2], e = epoll_create1(EPOLL_CLOEXEC); IS(e >= 0 && fcntl(e, F_GETFD) == FD_CLOEXEC); IS(!pipe(p) && !pipe(q));
  struct epoll_event ev = {EPOLLIN, {.u64 = 1}};
  IS(!epoll_ctl(e, EPOLL_CTL_ADD, p[0], &ev)); IS(epoll_ctl(e, EPOLL_CTL_ADD, p[0], &ev) < 0 && errno == EEXIST); IS(epoll_ctl(e, EPOLL_CTL_DEL, q[0], &ev) < 0 && errno == ENOENT);
  IS(epoll_ctl(e, EPOLL_CTL_ADD, e, &ev) < 0 && errno == EINVAL); IS(epoll_ctl(p[0], EPOLL_CTL_ADD, q[0], &ev) < 0 && errno == EINVAL); IS(epoll_ctl(e, EPOLL_CTL_ADD, 99, &ev) < 0 && errno == EBADF);
  ready(e, 0); IS(write(p[1], "x", 1) == 1); ready(e, 0);
  ev = (struct epoll_event){EPOLLOUT, {.u64 = 2}}; IS(!epoll_ctl(e, EPOLL_CTL_ADD, q[1], &ev)); ready(e, 0);
  ev = (struct epoll_event){EPOLLIN | EPOLLONESHOT, {.u64 = 3}}; IS(!epoll_ctl(e, EPOLL_CTL_MOD, p[0], &ev)); ready(e, 0); ready(e, 0);
  IS(!epoll_ctl(e, EPOLL_CTL_DEL, q[1], NULL)); ev.events = EPOLLIN; IS(!epoll_ctl(e, EPOLL_CTL_MOD, p[0], &ev)); close(p[1]); ready(e, 0);
  long t = ms(); IS(!epoll_ctl(e, EPOLL_CTL_DEL, p[0], NULL)); ready(e, 30); printf("waited %d\n", ms() - t >= 25);
  /* A descriptor that is closed leaves the set. */
  int r[2]; IS(!pipe(r)); ev = (struct epoll_event){EPOLLOUT, {.u64 = 4}}; IS(!epoll_ctl(e, EPOLL_CTL_ADD, r[1], &ev)); ready(e, 0); close(r[1]); close(r[0]); ready(e, 0); printf("\n");
  close(p[0]); close(q[0]); close(q[1]); close(e);
}
static void eventfds(void) {
  uint64_t v = 0; int f = eventfd(3, EFD_NONBLOCK | EFD_CLOEXEC); IS(f >= 0 && fcntl(f, F_GETFD) == FD_CLOEXEC);
  IS(read(f, &v, 8) == 8); printf("%llu ", (unsigned long long)v); IS(read(f, &v, 8) < 0 && errno == EAGAIN); IS(read(f, &v, 4) < 0 && errno == EINVAL);
  v = 5; IS(write(f, &v, 8) == 8); v = 2; IS(write(f, &v, 8) == 8); IS(read(f, &v, 8) == 8); printf("%llu ", (unsigned long long)v);
  v = UINT64_MAX; IS(write(f, &v, 8) < 0 && errno == EINVAL);
  int e = epoll_create1(0); struct epoll_event ev = {EPOLLIN, {.u64 = 5}}; IS(!epoll_ctl(e, EPOLL_CTL_ADD, f, &ev)); ready(e, 0); v = 1; write(f, &v, 8); ready(e, 0);
  int s = eventfd(2, EFD_SEMAPHORE | EFD_NONBLOCK); IS(read(s, &v, 8) == 8 && v == 1 && read(s, &v, 8) == 8 && v == 1 && read(s, &v, 8) < 0 && errno == EAGAIN); printf("semaphore\n");
  close(f); close(s); close(e);
}
static void *wake(void *f) { struct timespec t = {0, 20000000}; nanosleep(&t, NULL); uint64_t v = 7; write(*(int *)f, &v, 8); return NULL; }
static void blocking(void) {
  int f = eventfd(0, 0), e = epoll_create1(0); uint64_t v; pthread_t t; struct epoll_event ev = {EPOLLIN, {.u64 = 6}}; IS(!epoll_ctl(e, EPOLL_CTL_ADD, f, &ev));
  pthread_create(&t, NULL, wake, &f); ready(e, 2000); IS(read(f, &v, 8) == 8); pthread_join(t, NULL); printf("woken by %llu\n", (unsigned long long)v);
  pthread_create(&t, NULL, wake, &f); IS(read(f, &v, 8) == 8); pthread_join(t, NULL); printf("read %llu\n", (unsigned long long)v); close(f); close(e);
}
static void waiting(void) {
  pid_t pid; char *argv[] = {"/bin/sh", "-c", "exit 5", NULL}; IS(!posix_spawn(&pid, argv[0], NULL, NULL, argv, environ));
  siginfo_t i = {0}; IS(!waitid(P_PID, pid, &i, WEXITED | WNOWAIT)); printf("%d %d %d ", i.si_pid == pid, i.si_code == CLD_EXITED, i.si_status);
  int s; IS(waitpid(pid, &s, 0) == pid); printf("%d ", WEXITSTATUS(s)); IS(waitid(P_PID, pid, &i, WEXITED) < 0 && errno == ECHILD);
  IS(!posix_spawn(&pid, argv[0], NULL, NULL, argv, environ)); IS(!waitid(P_ALL, 0, &i, WEXITED)); printf("%d %d\n", i.si_pid == pid, i.si_status);
}
static void files(void) {
  FILE *m = fopen("mounts", "w"); fputs("root / ext4 rw,relatime 0 1\n# a comment\n\nproc /proc proc rw,nosuid 0 0\n", m); fclose(m);
  m = setmntent("mounts", "r"); IS(m); struct mntent e, *x; char buf[256];
  while ((x = getmntent_r(m, &e, buf, sizeof buf))) printf("%s %s %s %s %d %d %d; ", x->mnt_fsname, x->mnt_dir, x->mnt_type, x->mnt_opts, x->mnt_freq, x->mnt_passno, hasmntopt(x, "nosuid") != NULL);
  endmntent(m); printf("\n");
  int in = open("mounts", O_RDONLY), out = open("copy", O_WRONLY | O_CREAT | O_TRUNC, 0644); off_t at = 5; IS(sendfile(out, in, &at, 10) == 10 && at == 15 && lseek(in, 0, SEEK_CUR) == 0);
  IS(sendfile(out, in, NULL, 4) == 4 && lseek(in, 0, SEEK_CUR) == 4); close(out); char got[20] = {0}; out = open("copy", O_RDONLY); read(out, got, 19); printf("%s\n", got); close(in); close(out);
  char v[8]; int f = open("copy", O_RDONLY); IS(fgetxattr(f, "user.none", v, 8) < 0); close(f); unlink("copy"); unlink("mounts");
}
static void *in_thread(void *a) { (void)a; return (void *)(intptr_t)(gettid() != getpid()); }
static void *try_lock(void *a) { int r = ftrylockfile(a); if (!r) funlockfile(a); return (void *)(intptr_t)r; }
static void rest(void) {
  long page = sysconf(_SC_PAGESIZE); char *at = mmap(NULL, page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); at[0] = 1; unsigned char in = 0; IS(!mincore(at, page, &in)); printf("%d ", in & 1); munmap(at, page);
  IS(mincore(at + 1, page, &in) < 0 && errno == EINVAL);
  pthread_t t; void *r; IS(gettid() == getpid()); pthread_create(&t, NULL, in_thread, NULL); pthread_join(t, &r); printf("%d ", (int)(intptr_t)r);
  flockfile(stdout); IS(!ftrylockfile(stdout)); funlockfile(stdout); pthread_create(&t, NULL, try_lock, stdout); pthread_join(t, &r); printf("%d ", r != NULL); funlockfile(stdout);
  pthread_create(&t, NULL, try_lock, stdout); pthread_join(t, &r); printf("%d ", r == NULL);
  errno = 0; printf("%d %d ", getpriority(PRIO_PROCESS, 0), errno);
  struct sysinfo s; IS(!sysinfo(&s)); printf("%d ", s.totalram > 0 && s.mem_unit > 0 && s.freeram <= s.totalram);
  Dl_info d; printf("%d ", dladdr((void *)rest, &d) != 0 && d.dli_fname != NULL);
  long phys = sysconf(_SC_PHYS_PAGES), free_pages = sysconf(_SC_AVPHYS_PAGES);
  struct rlimit as; IS(!getrlimit(RLIMIT_AS, &as));
  printf("%d %d %d\n", (size_t)as.rlim_cur != 0, sched_getcpu() >= 0, phys > 0 && free_pages > 0 && free_pages <= phys && get_phys_pages() == phys && get_avphys_pages() > 0 && get_nprocs() >= 1 && get_nprocs_conf() >= get_nprocs());
}
/* Reserving addresses and then using parts of them, as virtual machines do. 64 KiB is a whole number of pages on both systems. */
static void reserving(void) {
  enum { K = 65536 };
  char *r = mmap(NULL, 16 * K, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0); IS(r != MAP_FAILED);
  char *c = mmap(r + 2 * K, 2 * K, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0); IS(c == r + 2 * K);
  c[0] = 'x'; c[2 * K - 1] = 'y'; printf("%d %c%c ", c[1], c[0], c[2 * K - 1]);
  IS(mmap(r + 2 * K, K, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_NORESERVE, -1, 0) == r + 2 * K);
  IS(mmap(r + 2 * K, K, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == r + 2 * K); printf("%d %c ", c[0], c[2 * K - 1]);
  FILE *f = fopen("reserved", "w+"); fputs("from a file", f); fflush(f);
  char *m = mmap(r + 8 * K, K, PROT_READ, MAP_PRIVATE | MAP_FIXED, fileno(f), 0); IS(m == r + 8 * K); printf("%.11s %d ", m, m[11]); fclose(f); remove("reserved");
  IS(!munmap(r, 16 * K));
  /* The same memory again, perhaps: nobody sees what was left there. What is used stays when its protection changes. */
  r = mmap(NULL, 16 * K, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0); IS(r != MAP_FAILED);
  IS(!mprotect(r + 2 * K, 7 * K, PROT_READ | PROT_WRITE)); int left = 0; for (int i = 2 * K; i < 9 * K; i++) left |= r[i]; IS(!left);
  r[3 * K] = 'z'; IS(!mprotect(r + 3 * K, K, PROT_NONE) && !mprotect(r + 3 * K, K, PROT_READ)); IS(r[3 * K] == 'z');
  IS(mmap(r + 3 * K, 2 * K, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_NORESERVE, -1, 0) == r + 3 * K); IS(!r[3 * K]);
  r[4 * K] = 'w'; IS(!mprotect(r, 16 * K, PROT_READ | PROT_WRITE)); IS((r = mremap(r, 16 * K, 32 * K, MREMAP_MAYMOVE)) != MAP_FAILED); IS(!mprotect(r, 32 * K, PROT_READ)); IS(r[4 * K] == 'w' && !r[5 * K] && !r[31 * K]);
  IS(!munmap(r, 32 * K)); printf("given back\n");
}
/* The two agree on Linux, and event loops count on it. */
static void same_bits(void) {
  IS(POLLIN == EPOLLIN && POLLPRI == EPOLLPRI && POLLOUT == EPOLLOUT && POLLERR == EPOLLERR && POLLHUP == EPOLLHUP && POLLRDHUP == EPOLLRDHUP);
  int p[2]; IS(!pipe(p)); struct pollfd w = {p[1], POLLWRNORM, 0}, r = {p[0], POLLIN | POLLRDNORM, 0}; IS(poll(&w, 1, 0) == 1 && w.revents == POLLWRNORM && poll(&r, 1, 0) == 0);
  IS(write(p[1], "x", 1) == 1 && poll(&r, 1, 0) == 1 && r.revents == (POLLIN | POLLRDNORM)); close(p[0]); close(p[1]);
}
/* A connection that is not waited for: under way, then made or refused. */
static void connecting(void) {
  struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; socklen_t n = sizeof a; int e = -1; socklen_t size = sizeof e;
  int l = socket(AF_INET, SOCK_STREAM, 0), c = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0); IS(!bind(l, (void *)&a, n) && !listen(l, 1) && !getsockname(l, (void *)&a, &n));
  struct pollfd p = {c, POLLOUT, 0}; IS(connect(c, (void *)&a, n) == -1 && errno == EINPROGRESS); IS(poll(&p, 1, 5000) == 1 && p.revents == POLLOUT); IS(!getsockopt(c, SOL_SOCKET, SO_ERROR, &e, &size) && !e);
  IS(!connect(c, (void *)&a, n)); IS(connect(c, (void *)&a, n) == -1 && errno == EISCONN); close(c); close(l);
  c = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0); int s = epoll_create1(0); struct epoll_event ev = {EPOLLOUT, {.fd = c}}, got = {0};
  IS(connect(c, (void *)&a, n) == -1 && errno == EINPROGRESS); IS(!epoll_ctl(s, EPOLL_CTL_ADD, c, &ev) && epoll_wait(s, &got, 1, 5000) == 1 && got.events & EPOLLOUT);
  IS(!getsockopt(c, SOL_SOCKET, SO_ERROR, &e, &size) && e == ECONNREFUSED); IS(!getsockopt(c, SOL_SOCKET, SO_ERROR, &e, &size) && !e); close(s); close(c); printf("connected and refused\n");
}
/* What /proc tells of this process and of a child, as ps and the JDK read it. */
static void processes(void) {
  char text[4096]; int ppid = 0, threads = 0; unsigned long long start = 0; char state = 0;
  FILE *f = fopen("/proc/self/stat", "r"); size_t n = fread(text, 1, sizeof text - 1, f); fclose(f); text[n] = 0;
  char *after = strrchr(text, ')');
  int got = sscanf(after + 1, " %c %d %*d %*d %*d %*d %*u %*u %*u %*u %*u %*u %*u %*d %*d %*d %*d %d %*d %llu", &state, &ppid, &threads, &start);
  printf("stat %d %c %d %d %d\n", got, state, ppid == getppid(), threads, start < 100ull * 60 * 60 * 24 * 365);
  f = fopen("/proc/self/cmdline", "r"); n = fread(text, 1, sizeof text, f); fclose(f); printf("cmdline %s %d\n", strrchr(text, '/') ? strrchr(text, '/') + 1 : text, strlen(text) + 1 == n);
  f = fopen("/proc/self/status", "r"); int named = 0, pid = 0; while (fgets(text, sizeof text, f)) { named |= !strncmp(text, "Name:\t", 6); if (!strncmp(text, "Pid:", 4)) pid = atoi(text + 4); } fclose(f); printf("status %d %d\n", named, pid == getpid());
  pid_t child; char *argv[] = {"sleep", "1", NULL}; extern char **environ; posix_spawnp(&child, "sleep", NULL, NULL, argv, environ);
  snprintf(text, sizeof text, "/proc/%d/comm", child); f = fopen(text, "r"); fgets(text, sizeof text, f); fclose(f); printf("child %s", text);
  int listed = 0, self = 0; DIR *d = opendir("/proc"); for (struct dirent *e; (e = readdir(d));) { listed |= atoi(e->d_name) == child; self |= !strcmp(e->d_name, "self"); } closedir(d); printf("listed %d %d\n", listed, self);
  kill(child, SIGKILL); waitpid(child, NULL, 0); snprintf(text, sizeof text, "/proc/%d/stat", child); printf("reaped %d %d\n", access(text, F_OK) == -1 && errno == ENOENT, (int)sysconf(_SC_CLK_TCK));
  f = fopen("/proc/stat", "r"); long btime = 0; while (fgets(text, sizeof text, f)) if (!strncmp(text, "btime ", 6)) btime = atol(text + 6); fclose(f); printf("booted %d\n", btime > 1000000000 && btime <= time(0));
}
/* times() counts in clock ticks, as sysconf says, like clock() does in its own unit. */
/* The old allocators that glibc still has. */
static void aligned(void) {
  char *p = memalign(64, 100), *v = valloc(10); printf("memalign %d valloc %d\n", p && (uintptr_t)p % 64 == 0, v && (uintptr_t)v % sysconf(_SC_PAGESIZE) == 0);
  /* Where temporary files go, which Java and others take from stdio.h. */
  printf("tmpdir %s\n", P_tmpdir);
  memset(p, 1, 100); memset(v, 2, 10); free(p); free(v);
}
static void ticks(void) {
  struct tms a, b; long tck = sysconf(_SC_CLK_TCK); clock_t r0 = times(&a), c0 = clock();
  volatile double x = 0; for (long i = 0; i < 100000000; i++) x += i * 0.5;
  clock_t r1 = times(&b), c1 = clock(); double cpu = (double)(c1 - c0) / CLOCKS_PER_SEC, user = (double)(b.tms_utime - a.tms_utime) / tck, real = (double)(r1 - r0) / tck;
  printf("ticks %ld %d %d %d\n", tck, cpu > 0.05, user > cpu - 0.05 && user < cpu + 0.05, real > cpu - 0.05 && real < cpu + 1);
}
int main(void) { setvbuf(stdout, NULL, _IONBF, 0); epolls(); eventfds(); blocking(); waiting(); files(); rest(); reserving(); same_bits(); connecting(); processes(); ticks(); aligned(); }
