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
int pipe(int [2]);
/* The C library's own versions say that nothing can be started. */
int access(const char *, int) __asm__("ure_access");
int faccessat(int, const char *, int, int) __asm__("ure_faccessat");
int dup(int);
int dup2(int, int);
int execv(const char *, char *const []);
int execve(const char *, char *const [], char *const []);
int execvp(const char *, char *const []);
uid_t getuid(void);
uid_t geteuid(void);
gid_t getgid(void);
gid_t getegid(void);
char *getlogin(void);
#ifdef __cplusplus
}
#endif
#endif
