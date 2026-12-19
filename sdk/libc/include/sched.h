/* Adds what libure.a provides to the C library's header. */
#include_next <sched.h>
#ifndef URE_SCHED_H
#define URE_SCHED_H
#ifdef __cplusplus
extern "C" {
#endif
#ifdef _GNU_SOURCE
/* There is one processor, number 0. */
int sched_getcpu(void);
#endif
#ifdef __cplusplus
}
#endif
#endif
