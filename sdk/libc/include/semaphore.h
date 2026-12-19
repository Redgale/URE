/* Adds what libure.a provides to the C library's header. */
#include_next <semaphore.h>
#ifndef URE_SEMAPHORE_H
#define URE_SEMAPHORE_H
#define __NEED_clockid_t
#include <bits/alltypes.h>
#ifdef __cplusplus
extern "C" {
#endif
int sem_clockwait(sem_t *__restrict, clockid_t, const struct timespec *__restrict);
#ifdef __cplusplus
}
#endif
#endif
