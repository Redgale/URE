/* musl's, with [.x.] and [=x=], as for Linux programs. The C library's regexec has the same form of a compiled expression. */
#define hidden __attribute__((__visibility__("hidden")))
#include "../musl/src/regex/regcomp.c"
