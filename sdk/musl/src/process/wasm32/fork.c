#define _GNU_SOURCE
#include <errno.h>
#include <unistd.h>
/* See vfork.c. */
#undef fork
pid_t fork(void) { errno = ENOSYS; return -1; }
