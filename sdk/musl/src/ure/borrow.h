#include <setjmp.h>
#include <sys/types.h>
/* A child that runs in its parent's memory, on the stack of the thread that made it, until it starts another program or ends. URE
   takes the thread's system calls as the child's meanwhile. The thread goes on as the parent by a jump. */
struct __ure_borrow { jmp_buf env; int child; struct __ure_borrow *outer; char **environment; struct __ure_signals { char all[1520]; } signals; };
enum { BORROW_END, BORROW_SHARED, BORROW_COPIED };
hidden int __ure_borrow_begin(struct __ure_borrow *, int kind);
/* Weak elsewhere: only programs that make children have it. */
hidden _Noreturn void __ure_borrow_end(struct __ure_borrow *);
/* In a child with a memory of its own: what the parent waits for is not its. */
hidden void __ure_signals_forked(void);
hidden void __ure_signals_save(struct __ure_signals *);
hidden void __ure_signals_restore(const struct __ure_signals *);
