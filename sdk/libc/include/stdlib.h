/* Adds what libure.a provides to the C library's header. */
#include_next <stdlib.h>
#ifndef URE_STDLIB_H
#define URE_STDLIB_H
#ifdef __cplusplus
extern "C" {
#endif
int system(const char *);
int mkstemp(char *);
char *mkdtemp(char *);
char *mktemp(char *);
#ifdef __cplusplus
}
#endif
#endif
