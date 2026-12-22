/* Linked into coreutils, with --wrap for each of these. URE has no permission bits: in URE's C library chmod succeeds when the file
   exists and changes nothing, and every file can be read and written. The wasi-libc that Rust uses answers ENOSYS instead, so cp
   complained about every directory it made, and cp -p failed; and it says that nobody may read or write anything, so mv asked before
   it replaced a file. Here these behave as in URE's C library. */
/* The start of wasi-libc's struct stat, and enough room for the rest. */
struct stat { _Alignas(16) unsigned long long device; unsigned long long number, links; unsigned mode; unsigned char rest[228]; };
_Static_assert(__builtin_offsetof(struct stat, mode) == 24, "as in wasi-libc");
#define WRAP(name, params, args, s) extern int __real_##name params; int __wrap_##name params { return known(__real_##name args, s); }
static int known(int r, struct stat *s) { if (!r) s->mode |= (s->mode & 0170000) == 0040000 ? 0755 : (s->mode & 0170000) == 0120000 ? 0777 : 0644; return r; }
WRAP(stat, (const char *path, struct stat *s), (path, s), s)
WRAP(lstat, (const char *path, struct stat *s), (path, s), s)
WRAP(fstat, (int fd, struct stat *s), (fd, s), s)
WRAP(fstatat, (int dir, const char *path, struct stat *s, int flags), (dir, path, s, flags), s)
int __wrap_chmod(const char *path, unsigned m) { struct stat s; (void)m; return __real_stat(path, &s); }
int __wrap_fchmod(int fd, unsigned m) { struct stat s; (void)m; return __real_fstat(fd, &s); }
int __wrap_fchmodat(int dir, const char *path, unsigned m, int flags) { struct stat s; (void)m; return __real_fstatat(dir, path, &s, flags); }
