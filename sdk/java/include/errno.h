#include_next <errno.h>
#ifndef ENODATA
/* WASI has no such error, so URE never reports it. */
#define ENODATA 200
#endif
