/* A browser gives a program a stack of about 1 MB, whatever its own is, and what it takes there cannot be seen from here. Whoever recurses
   deeply can go on on another one: the browser suspends the first until the function returns. */
#include <stdbool.h>
__attribute__((__import_module__("linux"), __import_name__("deeper"))) int __ure_import_deeper(void (*f)(void *), void *arg);
__attribute__((__export_name__("__ure_run"))) void __ure_run(void (*f)(void *), void *arg) { f(arg); }
/* Runs f(arg) with a new stack. False: the browser cannot do that, or not now, and f was not called. */
bool __ure_on_new_stack(void (*f)(void *), void *arg) { return __ure_import_deeper(f, arg) == 0; }
