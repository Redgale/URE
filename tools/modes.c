/* Linked into coreutils, with --wrap for each of these. The wasi-libc that Rust uses knows no modes: chmod answers ENOSYS, and stat says
   that nobody may read or write anything. Here they behave as in URE's C library (sdk/libc/files.c). */
/* The start of wasi-libc's struct stat, and enough room for the rest. */
struct stat { _Alignas(16) unsigned long long device; unsigned long long number, links; unsigned mode; unsigned char rest[228]; };
_Static_assert(__builtin_offsetof(struct stat, mode) == 24, "as in wasi-libc");
extern _Thread_local int errno;
extern __typeof__(sizeof 0) strlen(const char *);
int __wasilibc_find_relpath(const char *path, const char **from, char **relative, __typeof__(sizeof 0) size);
__attribute__((__import_module__("ure_v0"), __import_name__("chmod"))) int change(int dir, const char *path, __typeof__(sizeof 0) n, unsigned mode);
#define WRAP(name, params, args, s) extern int __real_##name params; int __wrap_##name params { return known(__real_##name args, s); }
static int known(int r, struct stat *s) {
  if (r) return r;
  /* The device number carries a mode that somebody set. */
  unsigned set = s->device >> 16;
  s->device &= 0xffff;
  /* Devices look like files to programs that only know WASI, and have a number of their own. */
  if (s->device == 2) { s->mode = 0020666; return r; }
  if (!(s->mode & 0170000)) s->mode |= 0010000;
  s->mode |= set ? set & 07777 : (s->mode & 0170000) == 0040000 ? 0755 : (s->mode & 0170000) == 0120000 ? 0777 : 0644;
  return r;
}
WRAP(stat, (const char *path, struct stat *s), (path, s), s)
WRAP(lstat, (const char *path, struct stat *s), (path, s), s)
WRAP(fstat, (int fd, struct stat *s), (fd, s), s)
WRAP(fstatat, (int dir, const char *path, struct stat *s, int flags), (dir, path, s, flags), s)
/* wasi-libc's numbers of errors are WASI's, which URE uses too. */
static int result(int r) { if (r >= 0) return 0; errno = -r; return -1; }
int __wrap_fchmod(int fd, unsigned m) { return result(change(fd, "", 0, m & 07777)); }
int __wrap_fchmodat(int dir, const char *path, unsigned m, int flags) {
  char buffer[4096], *relative = buffer; const char *from;
  (void)flags;
  if (dir != -2 && *path != '/') return result(change(dir, path, strlen(path), m & 07777));
  if ((dir = __wasilibc_find_relpath(path, &from, &relative, sizeof buffer)) < 0) return result(-44); /* ENOENT */
  return result(change(dir, relative, strlen(relative), m & 07777));
}
int __wrap_chmod(const char *path, unsigned m) { return __wrap_fchmodat(-2, path, m, 0); }
/* wasi-libc's utimensat refuses times before 1970. For filetime-wasm.rs, in nanoseconds. */
__attribute__((__import_module__("wasi_snapshot_preview1"), __import_name__("path_filestat_set_times")))
int set_times(int dir, int follow, const char *path, __typeof__(sizeof 0) n, long long read, long long changed, int which);
int ure_set_times(const char *path, long long read, long long changed, int follow) {
  char buffer[4096], *relative = buffer; const char *from;
  int dir = __wasilibc_find_relpath(path, &from, &relative, sizeof buffer);
  return result(dir < 0 ? -44 : -set_times(dir, follow, relative, strlen(relative), read, changed, 1 | 4));
}
/* For the crate jiff, which on WASI takes the time zone only from TZ: without it, the name that /etc/localtime leads to. */
long readlink(const char *, char *, __typeof__(sizeof 0));
char *__real_getenv(const char *);
char *__wrap_getenv(const char *name) {
  static char target[256]; static int read;
  char *is = __real_getenv(name);
  if (is || name[0] != 'T' || name[1] != 'Z' || name[2]) return is;
  if (!read) { read = 1; int e = errno; long n = readlink("/etc/localtime", target, sizeof target - 1); if (n < 0) errno = e; else target[n] = 0; }
  for (char *p = target; *p; p++) if (!__builtin_strncmp(p, "zoneinfo/", 9)) return p + 9;
  return 0;
}
