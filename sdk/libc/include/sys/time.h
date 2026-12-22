/* Adds what libure.a provides to the C library's header. */
#include_next <sys/time.h>
#ifndef URE_SYS_TIME_H
#define URE_SYS_TIME_H
#ifdef __cplusplus
extern "C" {
#endif
#define ITIMER_REAL 0
#define ITIMER_VIRTUAL 1
#define ITIMER_PROF 2
/* The C library's own refuse times before 1970, or do not exist. */
int utimes(const char *, const struct timeval[2]) __asm__("ure_utimes");
int lutimes(const char *, const struct timeval[2]) __asm__("ure_lutimes");
int futimes(int, const struct timeval[2]) __asm__("ure_futimes");
int futimesat(int, const char *, const struct timeval[2]) __asm__("ure_futimesat");
struct itimerval { struct timeval it_interval, it_value; };
int getitimer(int, struct itimerval *);
int setitimer(int, const struct itimerval *__restrict, struct itimerval *__restrict);
#ifdef __cplusplus
}
#endif
#endif
