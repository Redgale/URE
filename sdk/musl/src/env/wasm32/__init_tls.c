/* Thread-local variables. Clang finds them through __tls_base, which URE points at the block of whichever thread runs; the linker
   lays out the first thread's. New threads get a copy of how that was before anything changed it. */
#define SYSCALL_NO_TLS 1
#include <limits.h>
#include <string.h>
#include <sys/mman.h>
#include "pthread_impl.h"
#include "libc.h"
#include "syscall.h"

volatile int __thread_list_lock;
uintptr_t __ure_tp;
extern hidden _Thread_local char __ure_tls_end[1];
static struct pthread first;
static char *image;
static size_t length;
static size_t align;

int __set_thread_area(void *p) { __ure_tp = (uintptr_t)p; return 0; }
int __init_tp(void *p)
{
	pthread_t td = p;
	td->self = td;
	__set_thread_area(p);
	libc.can_do_threads = 1;
	td->detach_state = DT_JOINABLE;
	td->tid = __syscall(SYS_set_tid_address, &__thread_list_lock);
	td->locale = &libc.global_locale;
	td->robust_list.head = &td->robust_list.head;
	td->sysinfo = __sysinfo;
	td->next = td->prev = td;
	return 0;
}
/* `mem` has libc.tls_size bytes; the thread's own record is at their end, as on processors whose thread pointer is above. */
void *__copy_tls(unsigned char *mem)
{
	pthread_t td = (pthread_t)((uintptr_t)(mem + libc.tls_size - sizeof(struct pthread)) & -16);
	char *block = (char *)mem + (((uintptr_t)__builtin_wasm_tls_base() - (uintptr_t)mem) & (align - 1));
	memcpy(block, image, length);
	td->dtv = (uintptr_t *)block;
	return td;
}
void __init_tls(size_t *aux)
{
	first.dtv = __builtin_wasm_tls_base();
	length = __ure_tls_end + 1 - (char *)first.dtv;
	/* The linker does not tell what the block needs, but its own place satisfies it. */
	align = (uintptr_t)first.dtv & -(uintptr_t)first.dtv;
	align = align < 64 ? 64 : align > 4096 ? 4096 : align;
	image = (char *)__syscall(SYS_mmap2, 0, length, PROT_READ|PROT_WRITE, MAP_ANONYMOUS|MAP_PRIVATE, -1, 0);
	memcpy(image, first.dtv, length);
	libc.tls_align = align;
	libc.tls_size = (sizeof(struct pthread) + length + 2 * align + 15) & -16;
	__init_tp(&first);
}
