/* Adds what libure.a provides to the C library's header. */
#include_next <fcntl.h>
#ifndef URE_FCNTL_H
#define URE_FCNTL_H
#ifdef __cplusplus
extern "C" {
#endif
#define F_DUPFD 0
#undef O_CLOEXEC
#define O_CLOEXEC 0x00100000
#define F_DUPFD_CLOEXEC 1030
#define F_GETLK 5
#define F_SETLK 6
#define F_SETLKW 7
#define F_OFD_GETLK 36
#define F_OFD_SETLK 37
#define F_OFD_SETLKW 38
#define F_RDLCK 0
#define F_WRLCK 1
#define F_UNLCK 2
int fcntl(int, int, ...) __asm__("ure_fcntl");
/* Elsewhere O_RDONLY is 0, so programs leave it out. */
int open(const char *, int, ...) __asm__("ure_open");
int openat(int, const char *, int, ...) __asm__("ure_openat");
#ifdef __cplusplus
}
#endif
#endif
