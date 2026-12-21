/* Descriptors, permissions, users and temporary files. */
#include "ure.h"
#include <fcntl.h>
#include <grp.h>
#include <pwd.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/times.h>
#include <time.h>
#include <sys/file.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

int pipe(int fds[2]) { return result(ure_pipe(fds)); }
static int keep_private(int fd, int flags) { if (fd >= 0 && flags & O_CLOEXEC) ure_close_on_exec(fd, 1); return fd; }
int pipe2(int fds[2], int flags) { if (pipe(fds) < 0) return -1; keep_private(fds[0], flags); keep_private(fds[1], flags); if (flags & O_NONBLOCK) { fcntl(fds[0], F_SETFL, O_NONBLOCK); fcntl(fds[1], F_SETFL, O_NONBLOCK); } return 0; }
int dup(int fd) { return result(ure_dup(fd, -1)); }
int dup2(int fd, int to) { if (to < 0) { errno = EBADF; return -1; } return result(ure_dup(fd, to)); }
int dup3(int fd, int to, int flags) { if (fd == to) { errno = EINVAL; return -1; } return keep_private(dup2(fd, to), flags); }
int getdtablesize(void) { return ure_max_fds(UNCHANGED); }
void sync(void) { ure_sync(); }
int fchdir(int fd) { char path[4096]; int n = result(ure_fd_path(fd, path, sizeof path - 1)); if (n < 0) return -1; path[n] = 0; return chdir(path); }
/* what: 0 asks, 1 locks, 2 waits and locks */
static int record_lock(int fd, int what, int whose, struct flock *l) {
  off_t start = l->l_start, length = l->l_len;
  if (l->l_whence != SEEK_SET) {
    struct stat s;
    off_t from = l->l_whence == SEEK_CUR ? lseek(fd, 0, SEEK_CUR) : fstat(fd, &s) < 0 ? -1 : s.st_size;
    if (from < 0) return -1;
    start += from;
  }
  if (length < 0) { start += length; length = -length; }
  if (start < 0) { errno = EINVAL; return -1; }
  if (what) return result(ure_lock(fd, whose, start, length, l->l_type, what == 2));
  struct ure_locked found;
  int by = result(ure_locked_by(fd, whose, start, length, l->l_type == F_WRLCK, &found));
  if (by < 0) return -1;
  if (by) *l = (struct flock){found.alone ? F_WRLCK : F_RDLCK, SEEK_SET, found.start, found.length, by}; else l->l_type = F_UNLCK;
  return 0;
}
int flock(int fd, int what) {
  int kind = what & ~LOCK_NB;
  if (kind != LOCK_SH && kind != LOCK_EX && kind != LOCK_UN) { errno = EINVAL; return -1; }
  return result(ure_lock(fd, 2, 0, 0, kind == LOCK_SH ? 0 : kind == LOCK_EX ? 1 : 2, !(what & LOCK_NB)));
}
int lockf(int fd, int what, off_t length) {
  struct flock l = {F_WRLCK, SEEK_CUR, 0, length, 0};
  if (what == F_TEST) { if (record_lock(fd, 0, 0, &l) < 0) return -1; if (l.l_type == F_UNLCK) return 0; errno = EACCES; return -1; }
  if (what == F_ULOCK) l.l_type = F_UNLCK; else if (what != F_LOCK && what != F_TLOCK) { errno = EINVAL; return -1; }
  return record_lock(fd, what == F_LOCK ? 2 : 1, 0, &l);
}
int libc_fcntl(int, int, ...) __asm__("fcntl");
int fcntl(int fd, int what, ...) {
  va_list list;
  va_start(list, what);
  int n = va_arg(list, int);
  va_end(list);
  switch (what) {
    /* The argument is an address, which is as large as an int. */
    case F_GETLK: case F_SETLK: case F_SETLKW: return record_lock(fd, what - F_GETLK, 0, (struct flock *)n);
    case F_OFD_GETLK: case F_OFD_SETLK: case F_OFD_SETLKW: return record_lock(fd, what - F_OFD_GETLK, 1, (struct flock *)n);
    case F_DUPFD: case F_DUPFD_CLOEXEC: if (n < 0) { errno = EINVAL; return -1; } return result(ure_dup_above(fd, n, what == F_DUPFD_CLOEXEC));
    case F_GETFD: return result(ure_close_on_exec(fd, UNCHANGED)) < 0 ? -1 : ure_close_on_exec(fd, UNCHANGED) ? FD_CLOEXEC : 0;
    case F_SETFD: return result(ure_close_on_exec(fd, !!(n & FD_CLOEXEC))) < 0 ? -1 : 0;
    default: return libc_fcntl(fd, what, n);
  }
}

/* ---- Permissions, which a URE folder does not have: one user owns everything, and whatever is a program can be started ---- */
enum { ME = 1000 };
static mode_t mask = 022;
mode_t umask(mode_t m) { mode_t old = mask; mask = m & 0777; return old; }
int libc_stat(const char *restrict, struct stat *restrict) __asm__("stat");
int libc_lstat(const char *restrict, struct stat *restrict) __asm__("lstat");
int libc_fstat(int, struct stat *) __asm__("fstat");
int libc_fstatat(int, const char *restrict, struct stat *restrict, int) __asm__("fstatat");
static int complete(int r, struct stat *s) {
  if (r < 0) return r;
  s->st_uid = s->st_gid = ME;
  /* Devices look like files to programs that only know WASI, and have a number of their own. */
  if (s->st_dev == 2) s->st_mode = S_IFCHR;
  switch (s->st_mode & S_IFMT) {
    case S_IFDIR: s->st_mode |= 0755; break;
    case S_IFCHR: s->st_mode |= 0666; break;
    /* What has no kind for WASI is a pipe or a window. */
    case 0: s->st_mode = S_IFIFO | 0600; break;
    default: s->st_mode |= 0644;
  }
  return 0;
}
int libc_openat(int, const char *, int, ...) __asm__("openat");
int libc_open(const char *, int, ...) __asm__("open");
static int access_mode(int flags) { flags &= ~O_CLOEXEC; return flags & O_ACCMODE ? flags : flags | O_RDONLY; }
int open(const char *path, int flags, ...) { return keep_private(libc_open(path, access_mode(flags)), flags); }
/* WASI keeps a path inside the directory it is relative to. Unix lets it lead anywhere: this gives such a path from the root. */
static const char *outside(int dir, const char *path, char *full, size_t size) {
  size_t n = strlen(path);
  if (dir == AT_FDCWD || *path == '/') return path;
  if (strncmp(path, "../", 3) && strcmp(path, "..") && !strstr(path, "/../") && (n < 3 || strcmp(path + n - 3, "/.."))) return NULL;
  int at = ure_fd_path(dir, full, size);
  if (at < 0 || at + n + 2 > size) { errno = at < 0 ? -at : ENAMETOOLONG; return ""; }
  full[at] = '/';
  return memcpy(full + at + 1, path, n + 1), full;
}
int openat(int dir, const char *path, int flags, ...) {
  char full[4096];
  const char *from_root = outside(dir, path, full, sizeof full);
  if (from_root && !*from_root && *path) return -1;
  return from_root ? open(from_root, flags) : keep_private(libc_openat(dir, path, access_mode(flags)), flags);
}
/* These names stand for descriptors, which can be something else than a file. */
static int descriptor(const char *path) {
  if (strncmp(path, "/dev/", 5)) return -1;
  if (!strcmp(path + 5, "stdin")) return 0;
  if (!strcmp(path + 5, "stdout")) return 1;
  if (!strcmp(path + 5, "stderr")) return 2;
  return !strncmp(path + 5, "fd/", 3) && path[8] >= '0' && path[8] <= '9' ? atoi(path + 8) : -1;
}
int fstat(int fd, struct stat *s) { return complete(libc_fstat(fd, s), s); }
int stat(const char *restrict path, struct stat *restrict s) { int fd = descriptor(path); return fd >= 0 ? fstat(fd, s) : complete(libc_stat(path, s), s); }
int lstat(const char *restrict path, struct stat *restrict s) { int fd = descriptor(path); return fd >= 0 ? fstat(fd, s) : complete(libc_lstat(path, s), s); }
int fstatat(int dir, const char *restrict path, struct stat *restrict s, int flags) {
  char full[4096];
  const char *from_root = outside(dir, path, full, sizeof full);
  if (from_root && !*from_root && *path) return -1;
  return from_root ? stat(from_root, s) : complete(libc_fstatat(dir, path, s, flags), s);
}
/* Changing permissions only checks that the file exists. */
int chmod(const char *path, mode_t m) { struct stat s; (void)m; return stat(path, &s); }
int fchmod(int fd, mode_t m) { struct stat s; (void)m; return fstat(fd, &s); }
int fchmodat(int dir, const char *path, mode_t m, int flags) { (void)m; return faccessat(dir, path, F_OK, flags); }
static int owned(uid_t u, gid_t g) { if ((u == ME || u == (uid_t)-1) && (g == ME || g == (gid_t)-1)) return 0; errno = EPERM; return -1; }
int chown(const char *path, uid_t u, gid_t g) { struct stat s; return stat(path, &s) < 0 ? -1 : owned(u, g); }
int lchown(const char *path, uid_t u, gid_t g) { return chown(path, u, g); }
int fchown(int fd, uid_t u, gid_t g) { struct stat s; return fstat(fd, &s) < 0 ? -1 : owned(u, g); }
int fchownat(int dir, const char *path, uid_t u, gid_t g, int flags) { return faccessat(dir, path, F_OK, flags) < 0 ? -1 : owned(u, g); }
int libc_faccessat(int, const char *, int, int) __asm__("faccessat");
int faccessat(int dir, const char *path, int m, int flags) {
  int fd = descriptor(path);
  if (fd >= 0) { struct stat s; return fstat(fd, &s); }
  if (libc_faccessat(dir, path, m & ~X_OK, flags) < 0) return -1;
  if (!(m & X_OK)) return 0;
  /* Programs and scripts say what they are at their start. */
  char head[4];
  struct stat s;
  if ((fd = openat(dir, path, O_RDONLY)) < 0) return -1;
  int r = fstat(fd, &s), n = r < 0 || S_ISDIR(s.st_mode) ? 0 : (int)read(fd, head, sizeof head);
  close(fd);
  if (r == 0 && (S_ISDIR(s.st_mode) || (n >= 2 && !memcmp(head, "#!", 2)) || (n == 4 && !memcmp(head, "\0asm", 4)))) return 0;
  errno = EACCES;
  return -1;
}
int access(const char *path, int m) { return faccessat(AT_FDCWD, path, m, 0); }
int eaccess(const char *path, int m) { return access(path, m); }
int euidaccess(const char *path, int m) { return access(path, m); }
/* The browser's folders hold only files and folders. */
int mkfifo(const char *path, mode_t m) { (void)path; (void)m; errno = ENOTSUP; return -1; }
int mknod(const char *path, mode_t m, dev_t d) { (void)d; return mkfifo(path, m); }

/* ---- Users ---- */
uid_t getuid(void) { return ME; }
uid_t geteuid(void) { return ME; }
gid_t getgid(void) { return ME; }
gid_t getegid(void) { return ME; }
int setuid(uid_t u) { return owned(u, ME); }
int seteuid(uid_t u) { return owned(u, ME); }
int setgid(gid_t g) { return owned(ME, g); }
int setegid(gid_t g) { return owned(ME, g); }
int getgroups(int n, gid_t g[]) { if (n > 0) g[0] = ME; return 1; }
static struct passwd user = {"user", "", ME, ME, "", "/home/user", "/bin/bash"};
static int user_read, group_read;
struct passwd *getpwuid(uid_t u) { return u == ME ? &user : NULL; }
struct passwd *getpwnam(const char *name) { return strcmp(name, user.pw_name) ? NULL : &user; }
struct passwd *getpwent(void) { return user_read++ ? NULL : &user; }
void setpwent(void) { user_read = 0; }
void endpwent(void) { user_read = 0; }
static int found(const void *p, void *to, size_t n, void **result) { if (p) memcpy(to, p, n); *result = p ? to : NULL; return 0; }
int getpwuid_r(uid_t u, struct passwd *to, char *buffer, size_t n, struct passwd **result) { (void)buffer; (void)n; return found(getpwuid(u), to, sizeof *to, (void **)result); }
int getpwnam_r(const char *name, struct passwd *to, char *buffer, size_t n, struct passwd **result) { (void)buffer; (void)n; return found(getpwnam(name), to, sizeof *to, (void **)result); }
char *getlogin(void) { return user.pw_name; }
static char *no_members[] = {NULL};
static struct group group = {"user", "", ME, no_members};
struct group *getgrgid(gid_t g) { return g == ME ? &group : NULL; }
struct group *getgrnam(const char *name) { return strcmp(name, group.gr_name) ? NULL : &group; }
int getgrgid_r(gid_t g, struct group *to, char *buffer, size_t n, struct group **result) { (void)buffer; (void)n; return found(getgrgid(g), to, sizeof *to, (void **)result); }
int getgrnam_r(const char *name, struct group *to, char *buffer, size_t n, struct group **result) { (void)buffer; (void)n; return found(getgrnam(name), to, sizeof *to, (void **)result); }
int getgrouplist(const char *name, gid_t g, gid_t *to, int *n) { (void)name; int room = *n; *n = 1; if (room < 1) return -1; *to = g; return 1; }
int initgroups(const char *name, gid_t g) { (void)name; return owned(ME, g); }
struct group *getgrent(void) { return group_read++ ? NULL : &group; }
void setgrent(void) { group_read = 0; }
void endgrent(void) { group_read = 0; }

/* ---- Time zones ---- */
char *tzname[2] = {"UTC", "UTC"};
long timezone;
int daylight;
void tzset(void) {}

/* WASI's times() counts in nanoseconds, but sysconf says, as on Linux, that it counts in hundredths of a second. The time of the
   process is how long it has been running: its processor time is not measured. Children are not counted. */
clock_t times(struct tms *t) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  if (t) *t = (struct tms){.tms_utime = clock() / (CLOCKS_PER_SEC / 100)};
  return (clock_t)now.tv_sec * 100 + now.tv_nsec / 10000000;
}

/* ---- Limits ---- */
int libc_getrusage(int, struct rusage *) __asm__("getrusage");
int getrusage(int who, struct rusage *u) {
  memset(u, 0, sizeof *u);
  if (who == RUSAGE_CHILDREN) return 0;
  u->ru_maxrss = __builtin_wasm_memory_size(0) * 64;
  return libc_getrusage(who, u);
}
/* Nothing writes core files, so their largest size is only remembered. */
static struct rlimit core = {RLIM_INFINITY, RLIM_INFINITY};
/* Memory is what a program can grow to, less a page, so that the number fits in a size_t. */
int getrlimit(int what, struct rlimit *l) {
  if (what < 0 || what >= RLIM_NLIMITS) { errno = EINVAL; return -1; }
  if (what == RLIMIT_CORE) { *l = core; return 0; }
  rlim_t n = what == RLIMIT_NOFILE ? 1024 : what == RLIMIT_STACK ? 8 << 20 : what == RLIMIT_AS || what == RLIMIT_DATA ? (4ull << 30) - 65536 : RLIM_INFINITY;
  *l = (struct rlimit){what == RLIMIT_NOFILE ? (rlim_t)ure_max_fds(UNCHANGED) : n, n};
  return 0;
}
int setrlimit(int what, const struct rlimit *l) {
  struct rlimit now;
  if (getrlimit(what, &now) < 0) return -1;
  if (l->rlim_cur > l->rlim_max) { errno = EINVAL; return -1; }
  if (what == RLIMIT_CORE && l->rlim_max <= now.rlim_max) { core = *l; return 0; }
  if (what == RLIMIT_NOFILE && l->rlim_max <= now.rlim_max) return result(ure_max_fds(l->rlim_cur)) < 0 ? -1 : 0;
  if (l->rlim_cur == now.rlim_cur && l->rlim_max == now.rlim_max) return 0;
  errno = EPERM;
  return -1;
}

/* ---- Temporary files ---- */
static int unique(char *name, int (*make)(const char *)) {
  static const char letters[] = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  size_t n = strlen(name);
  if (n < 6 || strcmp(name + n - 6, "XXXXXX")) { errno = EINVAL; return -1; }
  for (int tries = 0; tries < 100; tries++) {
    for (size_t i = n - 6; i < n; i++) name[i] = letters[arc4random_uniform(sizeof letters - 1)];
    int r = make(name);
    if (r >= 0 || errno != EEXIST) return r;
  }
  return -1;
}
static int make_file(const char *p) { return open(p, O_RDWR | O_CREAT | O_EXCL, 0600); }
static int make_dir(const char *p) { return mkdir(p, 0700); }
static int is_free(const char *p) { struct stat s; if (stat(p, &s) == 0) { errno = EEXIST; return -1; } return 0; }
int mkstemp(char *name) { return unique(name, make_file); }
char *mkdtemp(char *name) { return unique(name, make_dir) < 0 ? NULL : name; }
char *mktemp(char *name) { if (unique(name, is_free) < 0) *name = 0; return name; }
char *tmpnam(char *to) { static char own[L_tmpnam]; char *p = mktemp(strcpy(to ? to : own, "/tmp/tmp.XXXXXX")); return *p ? p : NULL; }
FILE *tmpfile(void) {
  char name[] = "/tmp/tmp.XXXXXX";
  int fd = mkstemp(name);
  if (fd < 0) return NULL;
  unlink(name);
  FILE *f = fdopen(fd, "w+");
  if (!f) close(fd);
  return f;
}
long libc_sysconf(int) __asm__("sysconf");
/* The memory is what a program can grow to, 4 GiB, as sysinfo says: less a page, so that programs that multiply the pages by their
   size in a long, as on 32-bit Linux, get it rather than 0 (WebKit's ramSize). */
long sysconf(int what) {
  long used = __builtin_wasm_memory_size(0);
  switch (what) {
  case _SC_OPEN_MAX: return ure_max_fds(UNCHANGED);
  case _SC_PHYS_PAGES: return 65535;
  case _SC_AVPHYS_PAGES: return used < 65535 ? 65535 - used : 0;
  default: return libc_sysconf(what);
  }
}
