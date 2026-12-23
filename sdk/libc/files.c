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
#include <sys/time.h>
#include <unistd.h>
#include <utime.h>
#include <wasi/api.h>

int pipe(int fds[2]) { return result(ure_pipe(fds)); }
static int keep_private(int fd, int flags) { if (fd >= 0 && flags & O_CLOEXEC) ure_close_on_exec(fd, 1); return fd; }
int pipe2(int fds[2], int flags) { if (pipe(fds) < 0) return -1; keep_private(fds[0], flags); keep_private(fds[1], flags); if (flags & O_NONBLOCK) { fcntl(fds[0], F_SETFL, O_NONBLOCK); fcntl(fds[1], F_SETFL, O_NONBLOCK); } return 0; }
int dup(int fd) { return result(ure_dup(fd, -1)); }
int dup2(int fd, int to) { if (to < 0) { errno = EBADF; return -1; } return result(ure_dup(fd, to)); }
int dup3(int fd, int to, int flags) { if (fd == to) { errno = EINVAL; return -1; } return keep_private(dup2(fd, to), flags); }
int getdtablesize(void) { return ure_max_fds(UNCHANGED); }
void sync(void) { ure_sync(); }
/* The C library for WASI keeps the folder to itself. */
int in_library(const char *path) __asm__("chdir");
int chdir(const char *path) {
  char now[4096];
  if (in_library(path) < 0) return -1;
  if (getcwd(now, sizeof now)) ure_tell_folder(now, strlen(now));
  return 0;
}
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

/* ---- Permissions: one user owns everything. URE keeps the modes that somebody set; what has none can be started if it is a program ---- */
enum { ME = 1000 };
mode_t umask(mode_t m) { return ure_umask(m & 0777); }
int libc_stat(const char *restrict, struct stat *restrict) __asm__("stat");
int libc_lstat(const char *restrict, struct stat *restrict) __asm__("lstat");
int libc_fstat(int, struct stat *) __asm__("fstat");
int libc_fstatat(int, const char *restrict, struct stat *restrict, int) __asm__("fstatat");
/* WASI's times are nanoseconds without a sign. Those before 1970 look like the 26th century. */
static void signed_time(struct timespec *t) {
  int64_t ns = (int64_t)((uint64_t)t->tv_sec * 1000000000 + t->tv_nsec);
  t->tv_sec = ns / 1000000000; t->tv_nsec = ns % 1000000000;
  if (t->tv_nsec < 0) { t->tv_nsec += 1000000000; t->tv_sec--; }
}
static int complete(int r, struct stat *s) {
  if (r < 0) return r;
  signed_time(&s->st_atim); signed_time(&s->st_mtim); signed_time(&s->st_ctim);
  /* The device number carries a mode that somebody set. */
  unsigned set = s->st_dev >> 16;
  s->st_dev &= 0xffff;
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
  if (set) s->st_mode = (s->st_mode & S_IFMT) | (set & 07777);
  return 0;
}
int libc_openat(int, const char *, int, ...) __asm__("openat");
int libc_open(const char *, int, ...) __asm__("open");
static int access_mode(int flags) { flags &= ~O_CLOEXEC; return flags & O_ACCMODE ? flags : flags | O_RDONLY; }
static mode_t creation(int flags, va_list list) { mode_t m = flags & O_CREAT ? va_arg(list, mode_t) : 0; if (flags & O_CREAT) ure_next_mode(m); return m; }
int open(const char *path, int flags, ...) { va_list list; va_start(list, flags); creation(flags, list); va_end(list); return keep_private(libc_open(path, access_mode(flags)), flags); }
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
  va_list list; va_start(list, flags); mode_t mode = creation(flags, list); va_end(list);
  char full[4096];
  const char *from_root = outside(dir, path, full, sizeof full);
  if (from_root && !*from_root && *path) return -1;
  return from_root ? open(from_root, flags, mode) : keep_private(libc_openat(dir, path, access_mode(flags)), flags);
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
static int has_mode(int dir, const char *path) {
  char full[4096]; struct stat s;
  const char *from_root = outside(dir, path, full, sizeof full);
  if (from_root && !*from_root && *path) return 0;
  return (from_root ? libc_stat(from_root, &s) : libc_fstatat(dir, path, &s, 0)) == 0 && s.st_dev >> 16;
}
int fstatat(int dir, const char *restrict path, struct stat *restrict s, int flags) {
  char full[4096];
  const char *from_root = outside(dir, path, full, sizeof full);
  if (from_root && !*from_root && *path) return -1;
  return from_root ? stat(from_root, s) : complete(libc_fstatat(dir, path, s, flags), s);
}
/* An open directory and a path in it, as WASI's calls want them. */
int __wasilibc_find_relpath(const char *path, const char **from, char **relative, size_t size);
static int place(int dir, const char *path, char *buffer, size_t size, const char **relative) {
  char full[4096];
  const char *from_root = outside(dir, path, full, sizeof full), *from;
  if (from_root && !*from_root && *path) return -1;
  if (!*path) { errno = ENOENT; return -1; }
  if (!from_root) { *relative = path; return dir; }
  int at = __wasilibc_find_relpath(from_root, &from, &buffer, size);
  if (at < 0) errno = ENOENT;
  *relative = buffer;
  return at;
}
int fchmodat(int dir, const char *path, mode_t m, int flags) {
  char buffer[4096]; const char *relative; struct stat s; int fd = descriptor(path);
  if (fd >= 0) return fchmod(fd, m);
  if ((flags & AT_SYMLINK_NOFOLLOW) && !fstatat(dir, path, &s, flags) && S_ISLNK(s.st_mode)) { errno = ENOTSUP; return -1; }
  int at = place(dir, path, buffer, sizeof buffer, &relative);
  return at < 0 ? -1 : result(ure_change_mode(at, relative, strlen(relative), m)) < 0 ? -1 : 0;
}
int chmod(const char *path, mode_t m) { return fchmodat(AT_FDCWD, path, m, 0); }
int fchmod(int fd, mode_t m) { return result(ure_change_mode(fd, "", 0, m)) < 0 ? -1 : 0; }
int libc_mkdirat(int, const char *, mode_t) __asm__("mkdirat");
int libc_mkdir(const char *, mode_t) __asm__("mkdir");
int mkdir(const char *path, mode_t m) { ure_next_mode(m & 01777); return libc_mkdir(path, m); }
int mkdirat(int dir, const char *path, mode_t m) {
  char full[4096];
  const char *from_root = outside(dir, path, full, sizeof full);
  if (from_root && !*from_root && *path) return -1;
  if (from_root) return mkdir(from_root, m);
  ure_next_mode(m & 01777);
  return libc_mkdirat(dir, path, m);
}
static int owned(uid_t u, gid_t g) { if ((u == ME || u == (uid_t)-1) && (g == ME || g == (gid_t)-1)) return 0; errno = EPERM; return -1; }
int chown(const char *path, uid_t u, gid_t g) { struct stat s; return stat(path, &s) < 0 ? -1 : owned(u, g); }
int lchown(const char *path, uid_t u, gid_t g) { return chown(path, u, g); }
int fchown(int fd, uid_t u, gid_t g) { struct stat s; return fstat(fd, &s) < 0 ? -1 : owned(u, g); }
int fchownat(int dir, const char *path, uid_t u, gid_t g, int flags) { return faccessat(dir, path, F_OK, flags) < 0 ? -1 : owned(u, g); }
int libc_faccessat(int, const char *, int, int) __asm__("faccessat");
int faccessat(int dir, const char *path, int m, int flags) {
  int fd = descriptor(path);
  struct stat s;
  if (fd >= 0) return fstat(fd, &s);
  if ((flags & AT_SYMLINK_NOFOLLOW ? fstatat(dir, path, &s, AT_SYMLINK_NOFOLLOW) : fstatat(dir, path, &s, 0)) < 0) return -1;
  if (!(m & 7) || S_ISCHR(s.st_mode) || S_ISLNK(s.st_mode)) return 0;
  if ((s.st_mode >> 6 & m & 7) == (m & 7)) return 0;
  /* Files without a mode of their own can be started when they look like programs. */
  if (S_ISREG(s.st_mode) && (s.st_mode >> 6 & m & 6) == (m & 6) && (s.st_mode & 07777) == 0644 && !has_mode(dir, path)) {
    char head[4];
    if ((fd = openat(dir, path, O_RDONLY)) < 0) return -1;
    int n = read(fd, head, sizeof head);
    close(fd);
    if ((n >= 2 && !memcmp(head, "#!", 2)) || (n == 4 && !memcmp(head, "\0asm", 4))) return 0;
  }
  errno = EACCES;
  return -1;
}
int access(const char *path, int m) { return faccessat(AT_FDCWD, path, m, 0); }
int eaccess(const char *path, int m) { return access(path, m); }
int euidaccess(const char *path, int m) { return access(path, m); }
static int make(int dir, const char *path, mode_t m) {
  char buffer[4096]; const char *relative;
  int at = place(dir, path, buffer, sizeof buffer, &relative);
  return at < 0 ? -1 : result(ure_make_pipe(at, relative, strlen(relative), m)) < 0 ? -1 : 0;
}
int mkfifoat(int dir, const char *path, mode_t m) { return make(dir, path, m & 07777); }
int mkfifo(const char *path, mode_t m) { return mkfifoat(AT_FDCWD, path, m); }
/* Pipes and empty files. Devices are for root. */
int mknodat(int dir, const char *path, mode_t m, dev_t d) {
  (void)d;
  if (S_ISFIFO(m)) return mkfifoat(dir, path, m);
  if (S_ISSOCK(m)) return make(dir, path, m);
  if (!S_ISREG(m) && (m & S_IFMT)) { errno = S_ISDIR(m) ? EINVAL : EPERM; return -1; }
  int fd = openat(dir, path, O_CREAT | O_EXCL | O_WRONLY, m & 07777);
  return fd < 0 ? -1 : close(fd);
}
int mknod(const char *path, mode_t m, dev_t d) { return mknodat(AT_FDCWD, path, m, d); }

/* ---- Times. wasi-libc refuses those before 1970 ---- */
static int which_times(const struct timespec t[2], int64_t ns[2]) {
  int flags = 0;
  for (int i = 0; i < 2; i++) {
    ns[i] = 0;
    if (!t || t[i].tv_nsec == UTIME_NOW) flags |= 2 << 2 * i;
    else if (t[i].tv_nsec == UTIME_OMIT) continue;
    else if (t[i].tv_nsec < 0 || t[i].tv_nsec >= 1000000000 || __builtin_mul_overflow(t[i].tv_sec, 1000000000, &ns[i]) || __builtin_add_overflow(ns[i], t[i].tv_nsec, &ns[i])) return -1;
    else flags |= 1 << 2 * i;
  }
  return flags;
}
int utimensat(int dir, const char *path, const struct timespec t[2], int flags) {
  char buffer[4096]; const char *relative; int64_t ns[2];
  int which = which_times(t, ns), at;
  if (which < 0 || flags & ~AT_SYMLINK_NOFOLLOW) { errno = EINVAL; return -1; }
  if ((at = place(dir, path, buffer, sizeof buffer, &relative)) < 0) return -1;
  int r = __wasi_path_filestat_set_times(at, flags & AT_SYMLINK_NOFOLLOW ? 0 : __WASI_LOOKUPFLAGS_SYMLINK_FOLLOW, relative, ns[0], ns[1], which);
  return r ? errno = r, -1 : 0;
}
int futimens(int fd, const struct timespec t[2]) {
  int64_t ns[2];
  int which = which_times(t, ns), r = which < 0 ? EINVAL : __wasi_fd_filestat_set_times(fd, ns[0], ns[1], which);
  return r ? errno = r, -1 : 0;
}
static const struct timespec *exactly(const struct timeval t[2], struct timespec out[2]) {
  for (int i = 0; t && i < 2; i++) out[i] = (struct timespec){t[i].tv_sec, t[i].tv_usec < 0 || t[i].tv_usec >= 1000000 ? -1 : t[i].tv_usec * 1000};
  return t ? out : NULL;
}
int utimes(const char *path, const struct timeval t[2]) { struct timespec s[2]; return utimensat(AT_FDCWD, path, exactly(t, s), 0); }
int lutimes(const char *path, const struct timeval t[2]) { struct timespec s[2]; return utimensat(AT_FDCWD, path, exactly(t, s), AT_SYMLINK_NOFOLLOW); }
int futimes(int fd, const struct timeval t[2]) { struct timespec s[2]; return futimens(fd, exactly(t, s)); }
int futimesat(int dir, const char *path, const struct timeval t[2]) { struct timespec s[2]; return utimensat(dir, path, exactly(t, s), 0); }
int utime(const char *path, const struct utimbuf *t) { return utimensat(AT_FDCWD, path, t ? (struct timespec[2]){{t->actime, 0}, {t->modtime, 0}} : NULL, 0); }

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

/* WASI's times() counts in nanoseconds, but sysconf says, as on Linux, that it counts in hundredths of a second. The time of the
   process is how long it has been running: its processor time is not measured. Children are not counted. */
clock_t times(struct tms *t) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  if (t) *t = (struct tms){.tms_utime = clock() / (CLOCKS_PER_SEC / 100)};
  return (clock_t)now.tv_sec * 100 + now.tv_nsec / 10000000;
}

/* ---- Buffers ---- */
int libc_setvbuf(FILE *, char *, int, size_t) __asm__("setvbuf");
int setvbuf(FILE *restrict f, char *restrict buffer, int mode, size_t size) {
  static char errors[1024];
  if (!buffer && mode != _IONBF && f == stderr) { buffer = errors; size = sizeof errors; }
  return libc_setvbuf(f, buffer, mode, size);
}
void setlinebuf(FILE *f) { setvbuf(f, NULL, _IOLBF, 0); }

/* ---- Limits ---- */
int libc_getrusage(int, struct rusage *) __asm__("getrusage");
int getrusage(int who, struct rusage *u) {
  memset(u, 0, sizeof *u);
  if (who == RUSAGE_CHILDREN) return 0;
  u->ru_maxrss = __builtin_wasm_memory_size(0) * 64;
  return libc_getrusage(who, u);
}
/* Memory is what a program can grow to, less a page, so that the number fits in a size_t. */
int getrlimit(int what, struct rlimit *l) {
  if (result(ure_limit(what, 0, l)) < 0) return -1;
  if ((what == RLIMIT_AS || what == RLIMIT_DATA) && l->rlim_max == RLIM_INFINITY) { l->rlim_max = (4ull << 30) - 65536; if (l->rlim_cur > l->rlim_max) l->rlim_cur = l->rlim_max; }
  return 0;
}
int setrlimit(int what, const struct rlimit *l) { struct rlimit to = *l; return result(ure_limit(what, 1, &to)) < 0 ? -1 : 0; }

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
  case _SC_ARG_MAX: { struct rlimit l; return getrlimit(RLIMIT_STACK, &l) < 0 || l.rlim_cur / 4 < 131072 ? 131072 : l.rlim_cur == RLIM_INFINITY ? 6 << 20 : l.rlim_cur / 4; }
  case _SC_OPEN_MAX: return ure_max_fds(UNCHANGED);
  case _SC_PHYS_PAGES: return 65535;
  case _SC_AVPHYS_PAGES: return used < 65535 ? 65535 - used : 0;
  default: return libc_sysconf(what);
  }
}
