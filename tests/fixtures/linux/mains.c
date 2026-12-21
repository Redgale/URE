/* Built once for each way to write main. */
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int say(int argc, char **argv, char **envp) { printf("%s %d %s %s\n", FORM, argc, argc > 1 ? argv[1] : "-", envp && *envp && getenv("GIVEN") ? getenv("GIVEN") : "-"); return argc; }
#if N == 0
int main(void) { return say(0, 0, environ); }
#elif N == 2
int main(int argc, char **argv) { return say(argc, argv, environ); }
#else
int main(int argc, char **argv, char **envp) { return say(argc, argv, envp); }
#endif
