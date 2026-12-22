#include <setjmp.h>
#include <signal.h>
/* sigsetjmp is a macro (setjmp.h), because the function that calls setjmp must be the program's own. */
void __ure_keep_mask(sigjmp_buf b, int keep)
{
	b->__fl = keep;
	if (keep) sigprocmask(SIG_SETMASK, 0, (sigset_t *)b->__ss);
}
_Noreturn void siglongjmp(sigjmp_buf b, int value)
{
	if (b->__fl) sigprocmask(SIG_SETMASK, (sigset_t *)b->__ss, 0);
	longjmp(b, value);
}
