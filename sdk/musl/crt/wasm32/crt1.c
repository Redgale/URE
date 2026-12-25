/* Where a program starts. As on Linux, URE lays out the arguments, the environment and the auxiliary vector on the stack. */
#include <features.h>
#include <stddef.h>
#define FROM_URE(n) __attribute__((__import_module__("linux"), __import_name__(n)))
FROM_URE("start_size") size_t __ure_import_start_size(void);
FROM_URE("start") void __ure_import_fill(long *);
int __main_void(void);
int __libc_start_main(int (*)(int, char **, char **), int, char **, void (*)(), void (*)(), void (*)());
extern int __ure_argc;
extern char **__ure_argv;

/* The linker makes one function that runs all constructors. It has to be called from here: musl's own version of this is a weak one
   beside its caller, which wins over any in the library, and without a call the linker runs all constructors at every export. */
void __wasm_call_ctors(void);
/* In programs that can load libraries (src/ldso/dlopen.c): those that this one names. Theirs run first. */
__attribute__((__weak__, __visibility__("hidden"))) void __ure_libraries_begin(void);
__attribute__((__visibility__("hidden"))) void __libc_start_init(void) { if (__ure_libraries_begin) __ure_libraries_begin(); __wasm_call_ctors(); }

/* Clang names a main after its parameters: __main_void without any, __main_argc_argv with two, main with three. The linker takes
   from the C library whatever leads from the first of these to the one that the program has (src/ure/main*.c). */
static int start(int argc, char **argv, char **envp) { __ure_argc = argc; __ure_argv = argv; return __main_void(); }
__attribute__((__export_name__("_start"))) void _start(void)
{
	long p[__ure_import_start_size() / sizeof(long) + 4] __attribute__((__aligned__(16)));
	__ure_import_fill(p);
	__libc_start_main(start, p[0], (char **)(p + 1), 0, 0, 0);
}
