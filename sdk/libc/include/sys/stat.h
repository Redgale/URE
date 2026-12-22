/* Adds what libure.a provides to the C library's header. */
#include_next <sys/stat.h>
#ifndef URE_SYS_STAT_H
#define URE_SYS_STAT_H
#ifdef __cplusplus
extern "C" {
#endif
mode_t umask(mode_t);
int mkdir(const char *, mode_t) __asm__("ure_mkdir");
int mkdirat(int, const char *, mode_t) __asm__("ure_mkdirat");
/* The C library's own versions always fail. */
int chmod(const char *, mode_t) __asm__("ure_chmod");
int fchmod(int, mode_t) __asm__("ure_fchmod");
int fchmodat(int, const char *, mode_t, int) __asm__("ure_fchmodat");
/* These add an owner, permissions, pipes and devices. */
int stat(const char *__restrict, struct stat *__restrict) __asm__("ure_stat");
int lstat(const char *__restrict, struct stat *__restrict) __asm__("ure_lstat");
int fstat(int, struct stat *) __asm__("ure_fstat");
int fstatat(int, const char *__restrict, struct stat *__restrict, int) __asm__("ure_fstatat");
/* The C library's own refuse times before 1970. */
int utimensat(int, const char *, const struct timespec[2], int) __asm__("ure_utimensat");
int futimens(int, const struct timespec[2]) __asm__("ure_futimens");
int mkfifo(const char *, mode_t);
int mknod(const char *, mode_t, dev_t);
int mkfifoat(int, const char *, mode_t);
int mknodat(int, const char *, mode_t, dev_t);
#ifdef __cplusplus
}
#endif
#endif
