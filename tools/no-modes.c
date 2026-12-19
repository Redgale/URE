/* Linked into coreutils, with --wrap for each of these. URE has no permission bits: in URE's C library chmod
   succeeds when the file exists and changes nothing. The wasi-libc that Rust uses answers ENOSYS instead, so cp
   complained about every directory it made, and cp -p failed. Here these behave as in URE's C library. */
/* Only room for wasi-libc's struct stat matters here, which is smaller. */
struct stat { _Alignas(16) unsigned char bytes[256]; };
extern int stat(const char *, struct stat *);
extern int fstat(int, struct stat *);
extern int fstatat(int, const char *, struct stat *, int);
int __wrap_chmod(const char *path, unsigned m) { struct stat s; (void)m; return stat(path, &s); }
int __wrap_fchmod(int fd, unsigned m) { struct stat s; (void)m; return fstat(fd, &s); }
int __wrap_fchmodat(int dir, const char *path, unsigned m, int flags) { struct stat s; (void)m; return fstatat(dir, path, &s, flags); }
