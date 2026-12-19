#include_next <stdio.h>
#ifndef URE_JDK_STDIO
#define URE_JDK_STDIO
#ifdef __cplusplus
extern "C" {
#endif
void flockfile(FILE *);
void funlockfile(FILE *);
int ftrylockfile(FILE *);
#ifdef __cplusplus
}
#endif
#endif
