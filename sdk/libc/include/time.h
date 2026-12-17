/* Adds what libure.a provides to the C library's header. */
#include_next <time.h>
#ifndef URE_TIME_H
#define URE_TIME_H
#ifdef __cplusplus
extern "C" {
#endif
/* There is only UTC, as in the C library's localtime. */
extern char *tzname[2];
extern long timezone;
extern int daylight;
void tzset(void);
#ifdef __cplusplus
}
#endif
#endif
