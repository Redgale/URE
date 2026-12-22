/* Adds what libure.a provides to the C library's header, which warns that it has no tmpfile and tmpnam. */
#ifndef URE_STDIO_H
#define tmpfile ure_no_tmpfile
#define tmpnam ure_no_tmpnam
#endif
#include_next <stdio.h>
#ifndef URE_STDIO_H
#define URE_STDIO_H
#undef tmpfile
#undef tmpnam
#undef L_tmpnam
#define L_tmpnam 20
/* As in glibc and musl. Without it the JDK puts temporary files in /var/tmp. */
#ifndef P_tmpdir
#define P_tmpdir "/tmp"
#endif
#ifdef __cplusplus
extern "C" {
#endif
FILE *popen(const char *, const char *);
int pclose(FILE *);
FILE *tmpfile(void);
char *tmpnam(char *);
/* The C library's own leave stderr without a buffer when they are given none. */
int setvbuf(FILE *__restrict, char *__restrict, int, size_t) __asm__("ure_setvbuf");
void setlinebuf(FILE *) __asm__("ure_setlinebuf");
/* One thread at a time may hold a stream; the same one may take it again. */
void flockfile(FILE *);
int ftrylockfile(FILE *);
void funlockfile(FILE *);
#ifdef __cplusplus
}
#endif
#endif
