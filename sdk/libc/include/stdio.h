/* Adds what libure.a provides to the C library's header. */
#include_next <stdio.h>
#ifndef URE_STDIO_H
#define URE_STDIO_H
#ifdef __cplusplus
extern "C" {
#endif
FILE *popen(const char *, const char *);
int pclose(FILE *);
#ifdef __cplusplus
}
#endif
#endif
