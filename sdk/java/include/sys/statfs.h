#pragma once
#include <sys/statvfs.h>
struct statfs { unsigned long f_type, f_bsize; unsigned long long f_blocks, f_bfree, f_bavail, f_files, f_ffree; struct { int __val[2]; } f_fsid; unsigned long f_namelen, f_frsize, f_flags; };
static inline void ure_statfs(const struct statvfs *v, struct statfs *s) { *s = (struct statfs){0, v->f_bsize, v->f_blocks, v->f_bfree, v->f_bavail, v->f_files, v->f_ffree, {{0, 0}}, v->f_namemax, v->f_frsize, v->f_flag}; }
static inline int statfs(const char *p, struct statfs *s) { struct statvfs v; if (statvfs(p, &v) < 0) return -1; ure_statfs(&v, s); return 0; }
static inline int fstatfs(int fd, struct statfs *s) { struct statvfs v; if (fstatvfs(fd, &v) < 0) return -1; ure_statfs(&v, s); return 0; }
