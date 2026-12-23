/* Adds what libure.a provides to the C library's header. */
#ifndef _WASI_EMULATED_GETPID
#define _WASI_EMULATED_GETPID
#endif
#include_next <unistd.h>
#ifndef URE_UNISTD_H
#define URE_UNISTD_H
#ifdef __cplusplus
extern "C" {
#endif
/* threads.c */
#undef _POSIX_THREADS
#undef _POSIX_SEMAPHORES
#undef _POSIX_BARRIERS
#undef _POSIX_READER_WRITER_LOCKS
#undef _POSIX_SPIN_LOCKS
#undef _POSIX_THREAD_ATTR_STACKADDR
#undef _POSIX_THREAD_ATTR_STACKSIZE
#undef _POSIX_TIMEOUTS
#define _POSIX_THREADS _POSIX_VERSION
#define _POSIX_SEMAPHORES _POSIX_VERSION
#define _POSIX_BARRIERS _POSIX_VERSION
#define _POSIX_READER_WRITER_LOCKS _POSIX_VERSION
#define _POSIX_SPIN_LOCKS _POSIX_VERSION
#define _POSIX_THREAD_ATTR_STACKADDR _POSIX_VERSION
#define _POSIX_THREAD_ATTR_STACKSIZE _POSIX_VERSION
#define _POSIX_TIMEOUTS _POSIX_VERSION
int pipe(int [2]);
int pipe2(int [2], int);
/* The C library's own versions say that nothing can be started. */
int access(const char *, int) __asm__("ure_access");
int faccessat(int, const char *, int, int) __asm__("ure_faccessat");
long sysconf(int) __asm__("ure_sysconf");
int eaccess(const char *, int);
int euidaccess(const char *, int);
int dup(int);
int dup2(int, int);
int dup3(int, int, int);
/* Only programs prepared with Binaryen's Asyncify can fork, as /usr/src/bash/build.sh shows. Others get ENOSYS: use posix_spawn. */
pid_t fork(void);
pid_t vfork(void);
int execv(const char *, char *const []);
int execve(const char *, char *const [], char *const []);
int execvp(const char *, char *const []);
int execvpe(const char *, char *const [], char *const []);
int execl(const char *, const char *, ...);
int execlp(const char *, const char *, ...);
int execle(const char *, const char *, ...);
pid_t getppid(void);
int nice(int);
pid_t getpgrp(void);
pid_t getpgid(pid_t);
int setpgid(pid_t, pid_t);
pid_t setsid(void);
pid_t getsid(pid_t);
pid_t tcgetpgrp(int);
int tcsetpgrp(int, pid_t);
char *ttyname(int);
int ttyname_r(int, char *, size_t);
char *ctermid(char *);
unsigned alarm(unsigned);
int pause(void);
int chown(const char *, uid_t, gid_t);
int fchown(int, uid_t, gid_t);
int lchown(const char *, uid_t, gid_t);
int getgroups(int, gid_t []);
int getdtablesize(void);
int chdir(const char *) __asm__("ure_chdir");
int fchdir(int);
int lockf(int, int, off_t);
void sync(void);
int fchownat(int, const char *, uid_t, gid_t, int);
uid_t getuid(void);
uid_t geteuid(void);
gid_t getgid(void);
gid_t getegid(void);
int setuid(uid_t);
int seteuid(uid_t);
int setgid(gid_t);
int setegid(gid_t);
char *getlogin(void);
/* The first thread's number is the process's. */
pid_t gettid(void);
#ifdef __cplusplus
}
#endif
#endif
