/* Adds what libure.a provides to the C library's header. */
#include_next <signal.h>
#ifndef URE_SIGNAL_H
#define URE_SIGNAL_H
#ifdef __cplusplus
extern "C" {
#endif
#include <sys/types.h>
#include <__typedef_sigset_t.h>
int kill(pid_t, int);
#ifndef SIG_BLOCK
#define SIG_BLOCK 0
#define SIG_UNBLOCK 1
#define SIG_SETMASK 2
#endif
#define SA_NOCLDSTOP 1
#define SA_NOCLDWAIT 2
#define SA_SIGINFO 4
#define SA_RESTART 0x10000000
#define SA_NODEFER 0x40000000
#define SA_RESETHAND 0x80000000
struct sigaction { void (*sa_handler)(int); sigset_t sa_mask; int sa_flags; };
int sigemptyset(sigset_t *);
int sigfillset(sigset_t *);
int sigaddset(sigset_t *, int);
int sigdelset(sigset_t *, int);
int sigismember(const sigset_t *, int);
int sigprocmask(int, const sigset_t *__restrict, sigset_t *__restrict);
int sigaction(int, const struct sigaction *__restrict, struct sigaction *__restrict);
#ifdef __cplusplus
}
#endif
#endif
