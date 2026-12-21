/* Adds what libure.a provides to the C library's header. */
#include_next <pthread.h>
#ifndef URE_PTHREAD_H
#define URE_PTHREAD_H
#ifdef __cplusplus
extern "C" {
#endif
#ifdef __cplusplus
[[noreturn]]
#else
_Noreturn
#endif
void pthread_exit(void *);
/* As sched_setscheduler, for one thread (sched.h). */
int pthread_getschedparam(pthread_t, int *__restrict, struct sched_param *__restrict);
int pthread_setschedparam(pthread_t, int, const struct sched_param *);
#ifdef __cplusplus
}
#endif
#endif
