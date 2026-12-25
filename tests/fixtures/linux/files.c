/* Files, directories, descriptors and time through Linux's C library. Must print the same on Linux and in URE. Runs in an empty directory. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <glob.h>
#include <limits.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/sendfile.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>
#include <linux/limits.h>
#include <linux/version.h>
#ifndef __linux__
#error not Linux
#endif
#define IS(x) do { if (!(x)) { printf("line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); fflush(stdout); _exit(1); } } while (0)
#define FAILS(x, e) do { errno = 0; long r_ = (long)(x); if (r_ != -1 || errno != e) { printf("line %d: %s gave %ld, %s, not %s\n", __LINE__, #x, r_, strerror(errno), strerror(e)); fflush(stdout); _exit(1); } } while (0)

static int by_name(const void *a, const void *b) { return strcmp(*(char **)a, *(char **)b); }
static void list(const char *dir) {
  DIR *d = opendir(dir); IS(d); char *names[64]; int n = 0;
  for (struct dirent *e; (e = readdir(d));) { char s[300]; sprintf(s, "%s%s", e->d_name, e->d_type == DT_DIR ? "/" : e->d_type == DT_REG ? "" : "?"); names[n++] = strdup(s); }
  IS(!closedir(d)); qsort(names, n, sizeof *names, by_name); printf("%s:", dir); for (int i = 0; i < n; i++) printf(" %s", names[i]); printf("\n");
}
static void numbers(void) {
  printf("errno %d %d %d %d %d %d %d %d\n", ENOENT, EAGAIN, EEXIST, ENOTEMPTY, ENOSYS, ELOOP, ENOTSUP, ETIMEDOUT);
  printf("flags %o %o %o %o %o %o\n", O_CREAT, O_EXCL, O_TRUNC, O_APPEND, O_NONBLOCK, O_CLOEXEC);
  printf("page %ld path %d ticks %ld\n", sysconf(_SC_PAGESIZE), PATH_MAX, sysconf(_SC_CLK_TCK));
}
static void files(void) {
  struct stat s; char b[64] = "";
  int f = open("a", O_RDWR | O_CREAT | O_EXCL, 0644); IS(f == 3); FAILS(open("a", O_RDWR | O_CREAT | O_EXCL, 0644), EEXIST); FAILS(open("none", O_RDONLY), ENOENT); FAILS(open("a/b", O_RDONLY), ENOTDIR);
  IS(write(f, "0123456789", 10) == 10 && lseek(f, 4, SEEK_SET) == 4 && read(f, b, 3) == 3); printf("%s ", b);
  IS(pwrite(f, "XY", 2, 1) == 2 && pread(f, b, 10, 0) == 10 && lseek(f, 0, SEEK_CUR) == 7); printf("%.10s ", b);
  struct iovec v[2] = {{b, 2}, {b + 10, 3}}; IS(lseek(f, 0, SEEK_SET) == 0 && readv(f, v, 2) == 5); printf("%.2s|%.3s ", b, b + 10); IS(writev(f, v, 2) == 5);
  IS(!fstat(f, &s) && S_ISREG(s.st_mode) && s.st_size == 10 && s.st_nlink == 1 && s.st_uid == getuid()); IS(!ftruncate(f, 1 << 20) && !fstat(f, &s)); printf("%lld ", (long long)s.st_size);
  FAILS(lseek(f, -1, SEEK_SET), EINVAL); IS(!close(f)); FAILS(close(f), EBADF); FAILS(read(f, b, 1), EBADF); FAILS(fstat(99, &s), EBADF);
  f = open("a", O_WRONLY | O_TRUNC | O_APPEND); IS(f == 3 && write(f, "one\n", 4) == 4 && lseek(f, 0, SEEK_SET) == 0 && write(f, "two\n", 4) == 4); FAILS(read(f, b, 1), EBADF); IS((fcntl(f, F_GETFL) & (O_ACCMODE | O_APPEND)) == (O_WRONLY | O_APPEND)); IS(!fsync(f) && !close(f));
  FILE *g = fopen("a", "r"); IS(g); while (fgets(b, sizeof b, g)) printf("[%.3s]", b); IS(feof(g) && !fclose(g)); printf("\n");
}
static void directories(void) {
  struct stat s; char b[PATH_MAX], c[PATH_MAX];
  IS(!mkdir("d", 0755) && !mkdir("d/e", 0755)); FAILS(mkdir("d", 0755), EEXIST); FAILS(mkdir("x/y", 0755), ENOENT); FAILS(rmdir("d"), ENOTEMPTY); FAILS(unlink("d"), EISDIR); FAILS(rmdir("a"), ENOTDIR);
  int d = open("d", O_RDONLY | O_DIRECTORY | O_CLOEXEC); IS(d >= 0 && fcntl(d, F_GETFD) == FD_CLOEXEC); FAILS(open("a", O_RDONLY | O_DIRECTORY), ENOTDIR); FAILS(open("d", O_WRONLY), EISDIR); FAILS(read(d, b, 1), EISDIR);
  int f = openat(d, "inside", O_WRONLY | O_CREAT, 0600); IS(f >= 0 && !close(f)); f = openat(d, "../a", O_RDONLY); IS(f >= 0 && !close(f)); IS(!fstatat(d, "e", &s, 0) && S_ISDIR(s.st_mode)); IS(!fstatat(d, "", &s, AT_EMPTY_PATH) && S_ISDIR(s.st_mode));
  int p = open("d/inside", O_PATH); IS(p >= 0 && !fstat(p, &s) && S_ISREG(s.st_mode)); FAILS(read(p, b, 1), EBADF); IS(!close(p));
  IS(!rename("a", "d/a") && access("a", F_OK) && !access("d/a", R_OK | W_OK)); FAILS(rename("none", "b"), ENOENT); list("."); list("d");
  IS(getcwd(b, sizeof b) && !chdir("d/e") && getcwd(c, sizeof c)); IS(!strncmp(b, c, strlen(b))); printf("%s ", c + strlen(b)); IS(!access("../inside", F_OK) && !chdir("../..")); IS(realpath("d/../d/./e/..", c)); printf("%s ", c + strlen(b)); IS(!getcwd(c, 1) && errno == ERANGE);
  IS(!fchdir(d) && !access("inside", F_OK) && !chdir("..") && !close(d)); glob_t g; IS(!glob("d/*", 0, NULL, &g)); for (size_t i = 0; i < g.gl_pathc; i++) printf("%s ", g.gl_pathv[i]); globfree(&g); printf("\n");
  struct timespec t[2] = {{.tv_nsec = UTIME_OMIT}, {.tv_sec = 1000000000}}; IS(!utimensat(AT_FDCWD, "d/a", t, 0) && !stat("d/a", &s)); printf("changed %lld\n", (long long)s.st_mtime);
  struct stat u; f = open("gone", O_RDWR | O_CREAT, 0600); IS(f >= 0 && !unlink("gone") && !fstat(f, &u)); printf("%o, %d names\n", u.st_mode, (int) u.st_nlink); IS(!fchmod(f, 0640) && !fstat(f, &u)); printf("%o\n", u.st_mode); close(f);
  char name[] = "tmpXXXXXX"; f = mkstemp(name); IS(f >= 0 && strcmp(name, "tmpXXXXXX") && !unlink(name) && !close(f)); FILE *h = tmpfile(); IS(h && fputs("kept", h) >= 0); rewind(h); IS(fgets(b, 9, h)); printf("%s\n", b); fclose(h);
}
static void descriptors(void) {
  int p[2]; char b[16] = ""; IS(!pipe2(p, O_NONBLOCK | O_CLOEXEC)); FAILS(read(p[0], b, 1), EAGAIN); FAILS(lseek(p[0], 0, SEEK_CUR), ESPIPE); IS(fcntl(p[0], F_GETFL) & O_NONBLOCK && fcntl(p[1], F_GETFD) == FD_CLOEXEC);
  struct pollfd w[3] = {{p[0], POLLIN}, {p[1], POLLOUT}, {77, POLLIN}}; IS(poll(w, 3, 0) == 2); printf("%x %x %x ", w[0].revents, w[1].revents, w[2].revents == POLLNVAL);
  IS(write(p[1], "abc", 3) == 3); int n; IS(!ioctl(p[0], FIONREAD, &n) && n == 3 && poll(w, 1, -1) == 1); printf("%x ", w[0].revents); int q = dup(p[0]); IS(q >= 0 && fcntl(q, F_GETFD) == 0 && read(q, b, 9) == 3); printf("%s ", b);
  IS(dup2(q, 40) == 40 && dup3(q, 41, O_CLOEXEC) == 41 && fcntl(41, F_GETFD) == FD_CLOEXEC); FAILS(dup3(q, q, 0), EINVAL); IS(fcntl(q, F_DUPFD, 50) == 50); IS(!close(p[1]) && read(p[0], b, 1) == 0 && poll(w, 1, 0) == 1); printf("%x ", w[0].revents); for (int i = 0; i < 3; i++) close((int[]){40, 41, 50}[i]); close(q); close(p[0]);
  FAILS(ioctl(p[0], TIOCGWINSZ, b), EBADF); int f = open("d/a", O_RDONLY); struct winsize z; FAILS(ioctl(f, TIOCGWINSZ, &z), ENOTTY); IS(!isatty(f) && errno == ENOTTY); close(f);
  f = open("/dev/null", O_RDWR); IS(f >= 0 && write(f, b, 5) == 5 && read(f, b, 5) == 0); struct stat s; IS(!fstat(f, &s) && S_ISCHR(s.st_mode)); close(f); struct rlimit r; IS(!getrlimit(RLIMIT_NOFILE, &r) && r.rlim_cur >= 256); printf("null\n");
}
/* Into a pipe that is full: what did not go has not been read either. */
static void copying(void) {
  enum { SIZE = 300000 }; char *a = malloc(SIZE), *b = malloc(SIZE); for (int i = 0; i < SIZE; i++) a[i] = i * 7 + i / 251;
  int f = open("much", O_RDWR | O_CREAT, 0644), p[2]; IS(write(f, a, SIZE) == SIZE && lseek(f, 0, SEEK_SET) == 0 && !pipe(p) && !fcntl(p[1], F_SETFL, O_NONBLOCK));
  int sent = 0, got = 0, full = 0; ssize_t n;
  while (got < SIZE) {
    while (sent < SIZE && (n = sendfile(p[1], f, 0, SIZE - sent)) > 0) sent += n;
    if (sent < SIZE) { full += n == -1 && errno == EAGAIN; if (lseek(f, 0, SEEK_CUR) != sent) { printf("lost: %d are sent, but the file is at %d\n", sent, (int) lseek(f, 0, SEEK_CUR)); break; } }
    n = read(p[0], b + got, SIZE - got); if (n <= 0) break; got += n;
  }
  printf("%d copied, %s, the pipe was full: %d\n", got, memcmp(a, b, SIZE) ? "changed" : "the same", full > 0); close(f); close(p[0]); close(p[1]); free(a); free(b);
}
static void memory(void) {
  char *m = mmap(NULL, 10000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); IS(m != MAP_FAILED && !((size_t)m & 4095)); for (int i = 0; i < 10000; i++) IS(!m[i]); memset(m, 7, 10000);
  IS(!munmap(m + 4096, 4096)); m = mremap(m, 4096, 40000, MREMAP_MAYMOVE); IS(m != MAP_FAILED && m[4095] == 7 && !m[4096] && !m[39999]); IS(!munmap(m, 40000));
  int f = open("map", O_RDWR | O_CREAT, 0600); IS(write(f, "shared file", 11) == 11); m = mmap(NULL, 11, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0); IS(m != MAP_FAILED && !close(f)); printf("%s ", m); memcpy(m, "SHARED", 6); IS(!msync(m, 11, MS_SYNC) && !munmap(m, 11));
  char b[16] = ""; f = open("map", O_RDONLY); IS(read(f, b, 15) == 11); printf("%s ", b); m = mmap(NULL, 11, PROT_READ | PROT_WRITE, MAP_PRIVATE, f, 0); IS(m != MAP_FAILED); m[0] = '-'; IS(!munmap(m, 11) && pread(f, b, 1, 0) == 1 && *b == 'S');
  FAILS((long)mmap(NULL, 11, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0), EACCES); FAILS((long)mmap(NULL, 0, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0), EINVAL); close(f);
  size_t total = 0; void *p[200]; for (int i = 0; i < 200; i++) { size_t n = i * 997 + 1; IS((p[i] = malloc(n))); memset(p[i], i, n); total += n; } for (int i = 0; i < 200; i++) { IS(((unsigned char *)p[i])[i * 997] == i); free(p[i]); } printf("%zu\n", total);
}
static void times(void) {
  struct timespec a, b, w = {.tv_nsec = 20000000}; IS(!clock_gettime(CLOCK_MONOTONIC, &a) && !nanosleep(&w, NULL) && !clock_gettime(CLOCK_MONOTONIC, &b)); double ms = (b.tv_sec - a.tv_sec) * 1e3 + (b.tv_nsec - a.tv_nsec) / 1e6; printf("slept %d ", ms >= 20 && ms < 2000);
  IS(!clock_gettime(CLOCK_BOOTTIME, &a) && !clock_gettime(CLOCK_REALTIME, &b) && b.tv_sec > 1700000000); FAILS(clock_gettime(12345, &a), EINVAL); struct tm t; time_t z = 1000000000; char s[64]; IS(gmtime_r(&z, &t) && strftime(s, sizeof s, "%F %T", &t)); printf("%s ", s);
  unsigned r[2] = {0}; IS(syscall(SYS_getrandom, r, sizeof r, 0) == sizeof r && (r[0] || r[1])); IS(syscall(SYS_getpid) == getpid()); FAILS(syscall(100000), ENOSYS); printf("%d\n", BUFSIZ); printf("%.6f %.15Lg %a\n", 1 / 3.0, 1 / 3.0L, 0.1);
}
// Two descriptions of one file: what one holds, the other cannot have, until it lets go.
static void locks(void) {
  int a = open("locked", O_RDWR | O_CREAT, 0600), b = open("locked", O_RDONLY); IS(a >= 0 && b >= 0 && !flock(a, LOCK_EX | LOCK_NB)); FAILS(flock(b, LOCK_SH | LOCK_NB), EWOULDBLOCK); IS(!flock(a, LOCK_UN) && !flock(b, LOCK_SH) && !flock(a, LOCK_SH | LOCK_NB)); FAILS(flock(a, LOCK_EX | LOCK_NB), EWOULDBLOCK);
  IS(!flock(b, LOCK_UN | LOCK_NB) && !flock(a, LOCK_EX | LOCK_NB) && !close(a) && !flock(b, LOCK_EX | LOCK_NB)); FAILS(flock(b, LOCK_NB), EINVAL); FAILS(flock(b, LOCK_EX | LOCK_SH), EINVAL); close(b); puts("locks");
}
int main(void) { umask(022); numbers(); files(); directories(); descriptors(); copying(); locks(); memory(); times(); return 0; }
