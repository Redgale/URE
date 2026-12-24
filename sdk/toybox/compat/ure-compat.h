/* For toybox: system parts that a URE folder does not have. Nothing here pretends to work. */
#pragma once
#include <errno.h>
#include <stddef.h>
#include <sys/sysinfo.h>
/* The whole machine's memory, not what one program can have (sdk/libc/linux.c). */
int ure_machine(struct sysinfo *);
#define sysinfo(i) ure_machine(i)
#include <sys/types.h>
#define ENODATA ENOENT
#define TIOCNOTTY 0x5422
#define F_WRLCK 1
#define F_SETLK 6
struct statfs;
static inline int none(void) { errno = ENOSYS; return -1; }
static inline int chroot(const char *p) { (void)p; return none(); }
static inline int statfs(const char *p, struct statfs *s) { (void)p; (void)s; return none(); }
static inline int mknodat(int d, const char *p, mode_t m, dev_t n) { (void)d; (void)p; (void)m; (void)n; return none(); }
static inline ssize_t xattr_get(const char *p, const char *n, void *v, size_t s) { (void)p; (void)n; (void)v; (void)s; return none(); }
static inline ssize_t xattr_lget(const char *p, const char *n, void *v, size_t s) { (void)p; (void)n; (void)v; (void)s; return none(); }
static inline ssize_t xattr_fget(int f, const char *n, void *v, size_t s) { (void)f; (void)n; (void)v; (void)s; return none(); }
static inline ssize_t xattr_flist(int f, char *v, size_t s) { (void)f; (void)v; (void)s; return none(); }
static inline ssize_t xattr_fset(int f, const char *n, const void *v, size_t s, int o) { (void)f; (void)n; (void)v; (void)s; (void)o; return none(); }
#define syscall(...) none()
/* Only root may, and nobody is root in URE. */
#include <errno.h>
#include <stddef.h>
static inline int sethostname(const char *name, size_t n) { (void)name; (void)n; errno = EPERM; return -1; }
