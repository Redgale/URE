/* WASI's malloc.h, and the old allocators that glibc still has (sdk/libc/memory.c). */
#ifndef URE_MALLOC_H
#define URE_MALLOC_H
#include_next <malloc.h>
#ifdef __cplusplus
extern "C" {
#endif
void *memalign(size_t, size_t);
void *valloc(size_t);
#ifdef __cplusplus
}
#endif
#endif
