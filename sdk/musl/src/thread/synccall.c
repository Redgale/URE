/* Calls a function in the name of every thread. In URE a process has its ids, limits and the like once, so one thread does it for all.
   musl's own way needs signals that interrupt the other threads at any place. */
#include "pthread_impl.h"
void __synccall(void (*func)(void *), void *ctx) { func(ctx); }
