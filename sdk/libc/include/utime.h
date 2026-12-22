/* The C library's own refuses times before 1970. */
#include_next <utime.h>
#ifndef URE_UTIME_H
#define URE_UTIME_H
#ifdef __cplusplus
extern "C" {
#endif
int utime(const char *, const struct utimbuf *) __asm__("ure_utime");
#ifdef __cplusplus
}
#endif
#endif
