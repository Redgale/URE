/* For LLVM's libunwind/src/Unwind-wasm.c, which URE compiles again so that every thread has its own record of where an exception lands. */
#include <stddef.h>
#include <stdint.h>
#define _LIBUNWIND_EXPORT
#define _LIBUNWIND_TRACE_API(...)
__asm__(".globl __cpp_exception\n.tagtype __cpp_exception i32\n__cpp_exception:\n");
