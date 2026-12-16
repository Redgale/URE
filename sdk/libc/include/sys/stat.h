/* Adds what libure.a provides to the C library's header. */
#include_next <sys/stat.h>
#ifndef URE_SYS_STAT_H
#define URE_SYS_STAT_H
#ifdef __cplusplus
extern "C" {
#endif
mode_t umask(mode_t);
/* The C library's own versions always fail. */
int chmod(const char *, mode_t) __asm__("ure_chmod");
int fchmod(int, mode_t) __asm__("ure_fchmod");
#ifdef __cplusplus
}
#endif
#endif
