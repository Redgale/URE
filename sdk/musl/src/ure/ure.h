#include <features.h>
#include <stddef.h>
hidden long __ure_mmap(char *, size_t, int, int, int, long long);
hidden long __ure_munmap(char *, size_t);
hidden long __ure_msync(char *, size_t);
hidden long __ure_mremap(char *, size_t, size_t, int, char *);
hidden void __ure_memory_end(void);
weak hidden _Noreturn void __ure_end_thread(void);
hidden long __ure_sigaction(int, const void *, void *);
hidden long __ure_sigprocmask(int, const unsigned *, unsigned *);
hidden long __ure_sigsuspend(const unsigned *);
hidden long __ure_itimer(int, const long *, long *);
