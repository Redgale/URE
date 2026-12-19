/* Adds what libure.a provides to the C library's header. */
#include_next <dlfcn.h>
#ifndef URE_DLFCN_H
#define URE_DLFCN_H
#ifdef __cplusplus
extern "C" {
#endif
typedef struct { const char *dli_fname; void *dli_fbase; const char *dli_sname; void *dli_saddr; } Dl_info;
/* Knows which program or library an address belongs to, but not the names of functions. */
int dladdr(const void *, Dl_info *);
#ifdef __cplusplus
}
#endif
#endif
