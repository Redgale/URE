/* A fork whose child goes on beside its parent, from the same place. Only a program that is prepared for it can do this: Binaryen's
   Asyncify lets it leave its functions and enter them again (`xtask linux-cc-forks`, ADR 0047). Such a program links with
   -Wl,-u,__ure_true_fork; in others the child borrows the memory (borrow.c). */
#include <stdint.h>
#include "libc.h"
/* Takes the free end of the stack, where the calls are noted. Returns 0 in the child. */
__attribute__((__import_module__("ure_v0"), __import_name__("fork"))) int ure_fork(uintptr_t);
hidden int __ure_true_fork(void)
{
	extern hidden unsigned char __stack_low;
	return ure_fork(((uintptr_t)&__stack_low + 31) & ~(uintptr_t)15);
}
