/* Threads take turns, so whose turn it is can be an ordinary variable. */
extern __attribute__((__visibility__("hidden"))) uintptr_t __ure_tp;
static inline uintptr_t __get_tp(void) { return __ure_tp; }
#define MC_PC __gregs[0]
