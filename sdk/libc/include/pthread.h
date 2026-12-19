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
#ifdef __cplusplus
}
#endif
#endif
