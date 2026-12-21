/* Adds what libure.a provides to the C library's header. */
#include_next <sched.h>
#ifndef URE_SCHED_H
#define URE_SCHED_H
#ifdef __cplusplus
extern "C" {
#endif
/* Scheduling, which WASI's header leaves out: URE has only the ordinary kind, as Linux gives a user without privileges. */
#define SCHED_OTHER 0
#define SCHED_FIFO 1
#define SCHED_RR 2
#define SCHED_BATCH 3
#define SCHED_IDLE 5
#define SCHED_RESET_ON_FORK 0x40000000
int sched_get_priority_max(int);
int sched_get_priority_min(int);
int sched_getparam(pid_t, struct sched_param *);
int sched_setparam(pid_t, const struct sched_param *);
int sched_getscheduler(pid_t);
int sched_setscheduler(pid_t, int, const struct sched_param *);
#ifdef _GNU_SOURCE
/* There is one processor, number 0. */
int sched_getcpu(void);
#endif
#ifdef __cplusplus
}
#endif
#endif
