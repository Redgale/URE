/* Adds what libure.a provides to the C library's header. */
#include_next <signal.h>
#ifndef URE_SIGNAL_H
#define URE_SIGNAL_H
#ifdef __cplusplus
extern "C" {
#endif
#include <sys/types.h>
#include <time.h>
#include <__typedef_sigset_t.h>
int kill(pid_t, int);
int killpg(pid_t, int);
#ifndef SIG_BLOCK
#define SIG_BLOCK 0
#define SIG_UNBLOCK 1
#define SIG_SETMASK 2
#endif
#define SA_NOCLDSTOP 1
#define SA_NOCLDWAIT 2
#define SA_SIGINFO 4
#define SA_ONSTACK 0x08000000
#define SA_RESTART 0x10000000
#define SA_NODEFER 0x40000000
#define SA_RESETHAND 0x80000000
#define SI_USER 0
#define SI_QUEUE (-1)
#define SI_TIMER (-2)
#define SI_MESGQ (-3)
#define SI_ASYNCIO (-4)
#define CLD_EXITED 1
#define CLD_KILLED 2
#define CLD_DUMPED 3
#define CLD_TRAPPED 4
#define CLD_STOPPED 5
#define CLD_CONTINUED 6
/* Why a signal came, as Linux numbers it. URE has no hardware faults, so these are never reported; programs that print them need them. */
enum { ILL_ILLOPC = 1, ILL_ILLOPN, ILL_ILLADR, ILL_ILLTRP, ILL_PRVOPC, ILL_PRVREG, ILL_COPROC, ILL_BADSTK };
enum { FPE_INTDIV = 1, FPE_INTOVF, FPE_FLTDIV, FPE_FLTOVF, FPE_FLTUND, FPE_FLTRES, FPE_FLTINV, FPE_FLTSUB };
enum { SEGV_MAPERR = 1, SEGV_ACCERR };
enum { BUS_ADRALN = 1, BUS_ADRERR, BUS_OBJERR };
enum { TRAP_BRKPT = 1, TRAP_TRACE };
enum { POLL_IN = 1, POLL_OUT, POLL_MSG, POLL_ERR, POLL_PRI, POLL_HUP };
/* Signals above 31 carry no meaning of their own. */
#ifndef SIGRTMIN
#define SIGRTMIN 34
#define SIGRTMAX 64
#endif
union sigval { int sival_int; void *sival_ptr; };
/* For SIGCHLD this describes the child. Otherwise only the number is known: not who sent a signal, nor why. */
typedef struct { int si_signo, si_errno, si_code; pid_t si_pid; uid_t si_uid; int si_status; void *si_addr; union sigval si_value; } siginfo_t;
struct sigaction {
  union { void (*sa_handler)(int); void (*sa_sigaction)(int, siginfo_t *, void *); } ure_handler;
  sigset_t sa_mask;
  int sa_flags;
};
#define sa_handler ure_handler.sa_handler
#define sa_sigaction ure_handler.sa_sigaction
int sigemptyset(sigset_t *);
int sigfillset(sigset_t *);
int sigaddset(sigset_t *, int);
int sigdelset(sigset_t *, int);
int sigismember(const sigset_t *, int);
int sigprocmask(int, const sigset_t *__restrict, sigset_t *__restrict);
int pthread_sigmask(int, const sigset_t *__restrict, sigset_t *__restrict);
int pthread_kill(pthread_t, int);
int sigaction(int, const struct sigaction *__restrict, struct sigaction *__restrict);
int sigsuspend(const sigset_t *);
int sigpending(sigset_t *);
int siginterrupt(int, int);
/* Handlers run when a program calls the system. One that computes for long can call this now and then. */
void ure_poll_signals(void);
#ifdef __cplusplus
}
#endif
#endif
