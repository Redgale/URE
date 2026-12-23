/* wasi-libc's versions fail always, and are in one piece with functions that every program needs. */
#include_next <sys/statvfs.h>
#ifndef URE_SYS_STATVFS_H
#define URE_SYS_STATVFS_H
#ifdef __cplusplus
extern "C" {
#endif
int statvfs(const char *__restrict, struct statvfs *__restrict) __asm__("ure_statvfs");
int fstatvfs(int, struct statvfs *) __asm__("ure_fstatvfs");
#ifdef __cplusplus
}
#endif
#endif
