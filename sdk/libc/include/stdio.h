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
#ifdef __cplusplus
extern "C" {
#endif
FILE *popen(const char *, const char *);
int pclose(FILE *);
FILE *tmpfile(void);
char *tmpnam(char *);
#ifdef __cplusplus
}
#endif
#endif
