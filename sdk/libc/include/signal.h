/* Adds what libure.a provides to the C library's header. */
#include_next <signal.h>
#ifndef URE_SIGNAL_H
#define URE_SIGNAL_H
#ifdef __cplusplus
extern "C" {
#endif
#include <sys/types.h>
int kill(pid_t, int);
#ifdef __cplusplus
}
#endif
#endif
