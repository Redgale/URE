/* Adds what libure.a provides to the C library's header. */
#include_next <time.h>
#ifndef URE_TIME_H
#define URE_TIME_H
#ifdef __cplusplus
extern "C" {
#endif
/* Linux's coarse clocks are its others, less precise: here they are the same clocks. */
#define CLOCK_MONOTONIC_COARSE CLOCK_MONOTONIC
#define CLOCK_REALTIME_COARSE CLOCK_REALTIME
/* There is only UTC, as in the C library's localtime. */
extern char *tzname[2];
extern long timezone;
extern int daylight;
void tzset(void);
#ifdef __cplusplus
}
#endif
#endif
