/* Adds what libure.a provides to the C library's header. */
#include_next <sys/resource.h>
#ifndef URE_SYS_RESOURCE_H
#define URE_SYS_RESOURCE_H
#ifdef __cplusplus
extern "C" {
#endif
typedef unsigned long long rlim_t;
struct rlimit { rlim_t rlim_cur, rlim_max; };
#define RLIM_INFINITY (~0ULL)
#define RLIM_SAVED_CUR RLIM_INFINITY
#define RLIM_SAVED_MAX RLIM_INFINITY
#define RLIMIT_CPU 0
#define RLIMIT_FSIZE 1
#define RLIMIT_DATA 2
#define RLIMIT_STACK 3
#define RLIMIT_CORE 4
#define RLIMIT_NPROC 6
#define RLIMIT_NOFILE 7
#define RLIMIT_AS 9
#define RLIM_NLIMITS 16
/* Limits can be read. Only the size of core files, which nothing writes, and the number of descriptors can be changed: up to 1024, for this program and those it starts. */
/* Besides the times only ru_maxrss is known. */
int getrusage(int, struct rusage *) __asm__("ure_getrusage");
int getrlimit(int, struct rlimit *);
int setrlimit(int, const struct rlimit *);
/* Programs have no priorities here: each can make itself kinder, none less kind, and nothing runs differently. */
#define PRIO_PROCESS 0
#define PRIO_PGRP 1
#define PRIO_USER 2
int getpriority(int, id_t);
int setpriority(int, id_t, int);
#ifdef __cplusplus
}
#endif
#endif
