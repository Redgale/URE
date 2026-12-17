/* Adds what libure.a provides to the C library's header. */
#include_next <fcntl.h>
#ifndef URE_FCNTL_H
#define URE_FCNTL_H
#ifdef __cplusplus
extern "C" {
#endif
#define F_DUPFD 0
#define F_DUPFD_CLOEXEC 1030
int fcntl(int, int, ...) __asm__("ure_fcntl");
/* Elsewhere O_RDONLY is 0, so programs leave it out. */
int open(const char *, int, ...) __asm__("ure_open");
int openat(int, const char *, int, ...) __asm__("ure_openat");
#ifdef __cplusplus
}
#endif
#endif
