#define _GNU_SOURCE
#include <errno.h>
#include <unistd.h>
/* Called through a pointer, where the macro of <unistd.h> does not help, there is no point to come back to. */
#undef vfork
pid_t vfork(void) { errno = ENOSYS; return -1; }
