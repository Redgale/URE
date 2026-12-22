/* Memory by pages. The linear memory only grows, so what is unmapped is kept for the next caller. Files in memory are copies: a
   shared one is written back by msync, munmap and the end of the process, so programs do not see each other's changes before. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include "syscall.h"
#include "ure.h"
enum { PAGE = 4096, WASM_PAGE = 65536, SLAB = 170 };
/* A range of pages: free, or a shared file. */
struct range { struct range *next; char *at; size_t size; int fd; long long offset; };
static struct range *unused, *files, *spare;

/* The last 64 KiB of the 4 GiB stay out of reach: behind them the address would be 0 again. */
static size_t grow(size_t more) { return more > 65535 - __builtin_wasm_memory_size(0) ? -1 : __builtin_wasm_memory_grow(0, more); }
static struct range *record(void)
{
	if (!spare) {
		static struct range few[SLAB];
		static int had;
		struct range *more = few;
		if (had++) {
			size_t at = grow(1);
			if (at == (size_t)-1) return 0;
			more = (void *)(at * WASM_PAGE);
			for (size_t i = SLAB; i < WASM_PAGE / sizeof *more; i++) { more[i].next = spare; spare = more + i; }
		}
		for (int i = 0; i < SLAB; i++) { more[i].next = spare; spare = more + i; }
	}
	struct range *r = spare;
	spare = r->next;
	return r;
}
static void drop(struct range **at) { struct range *r = *at; *at = r->next; r->next = spare; spare = r; }
/* The list is sorted, and neighbours are joined. */
static int release(char *at, size_t size)
{
	struct range **p = &unused, *before = 0;
	while (*p && (*p)->at + (*p)->size < at) p = &(*p)->next;
	if ((before = *p) && before->at <= at + size) {
		char *end = before->at + before->size;
		if (at < before->at) before->at = at;
		if (at + size > end) end = at + size;
		before->size = end - before->at;
		while (before->next && before->next->at <= end) {
			char *e = before->next->at + before->next->size;
			if (e > end) end = e;
			drop(&before->next);
			before->size = end - before->at;
		}
		return 0;
	}
	struct range *r = record();
	if (!r) return -ENOMEM;
	*r = (struct range){ *p, at, size };
	*p = r;
	return 0;
}
/* Takes a range out of the unused ones. Returns whether all of it was there. */
static int claim(char *at, size_t size)
{
	for (struct range **p = &unused; *p; p = &(*p)->next) {
		struct range *r = *p;
		if (at < r->at || at + size > r->at + r->size) continue;
		size_t left = at - r->at, right = r->size - left - size;
		if (left && right) {
			struct range *n = record();
			if (!n) return 0;
			*n = (struct range){ r->next, at + size, right };
			r->next = n; r->size = left;
		} else if (left) r->size = left;
		else if (right) { r->at = at + size; r->size = right; }
		else drop(p);
		return 1;
	}
	return 0;
}
static char *pages(size_t size, char *hint)
{
	if (hint && claim(hint, size)) { memset(hint, 0, size); return hint; }
	for (struct range *r = unused; r; r = r->next) if (r->size >= size) {
		char *at = r->at;
		if (!claim(at, size)) return 0;
		memset(at, 0, size);
		return at;
	}
	/* The last unused range may reach to the end of memory, which then needs to grow less. */
	size_t end = __builtin_wasm_memory_size(0) * WASM_PAGE, tail = 0;
	for (struct range *r = unused; r; r = r->next) if (r->at + r->size == (char *)end) tail = r->size;
	size_t more = (size - tail + WASM_PAGE - 1) / WASM_PAGE;
	if (grow(more) == (size_t)-1) return 0;
	if (release((char *)end, more * WASM_PAGE)) return 0;
	char *at = (char *)end - tail;
	if (!claim(at, size)) return 0;
	memset(at, 0, tail);
	return at;
}
static long fill(char *at, size_t size, int fd, long long offset)
{
	for (size_t have = 0; have < size;) {
		long n = __syscall(SYS_pread64, fd, at + have, size - have, __SYSCALL_LL_PRW(offset + have));
		if (n == -EINTR) continue;
		if (n <= 0) return n;
		have += n;
	}
	return 0;
}
static long write_back(struct range *r, size_t from, size_t size)
{
	struct statx s;
	long e = __ure_syscall(SYS_statx, r->fd, (long)"", AT_EMPTY_PATH, 0x200, (long)&s, 0);
	if (e) return e;
	long long end = (long long)s.stx_size - r->offset;
	for (size_t to = from + size; from < to && from < end;) {
		size_t n = to - from < end - from ? to - from : end - from;
		long w = __syscall(SYS_pwrite64, r->fd, r->at + from, n, __SYSCALL_LL_PRW(r->offset + from));
		if (w == -EINTR) continue;
		if (w <= 0) return w;
		from += w;
	}
	return 0;
}
hidden long __ure_mmap(char *hint, size_t size, int prot, int flags, int fd, long long offset)
{
	int type = flags & MAP_TYPE, file = !(flags & MAP_ANON), fixed = flags & (MAP_FIXED | MAP_FIXED_NOREPLACE);
	if (!size || (offset & PAGE - 1) || (fixed && ((uintptr_t)hint & PAGE - 1)) || (type != MAP_PRIVATE && type != MAP_SHARED && type != MAP_SHARED_VALIDATE)) return -EINVAL;
	/* Code cannot be made by writing it into memory. */
	if (prot & PROT_EXEC && !file) return -EACCES;
	if (size > SIZE_MAX - PAGE) return -ENOMEM;
	size = (size + PAGE - 1) & -PAGE;
	int shared = file && type != MAP_PRIVATE && prot & PROT_WRITE;
	if (file) {
		long mode = __syscall(SYS_fcntl64, fd, F_GETFL);
		if (mode < 0) return mode;
		if ((mode & O_ACCMODE) == O_WRONLY || (shared && (mode & O_ACCMODE) != O_RDWR)) return -EACCES;
	}
	char *at;
	if (fixed) {
		if (hint + size < hint || (size_t)(hint + size) > __builtin_wasm_memory_size(0) * WASM_PAGE) return -ENOMEM;
		if (!claim(at = hint, size) && flags & MAP_FIXED_NOREPLACE & ~MAP_FIXED) return -EEXIST;
		memset(at, 0, size);
	} else if (!(at = pages(size, (char *)((uintptr_t)hint & -PAGE)))) return -ENOMEM;
	if (!file) return (long)at;
	long e = fill(at, size, fd, offset);
	if (!e && shared) {
		struct range *r = record();
		long own = __syscall(SYS_fcntl64, fd, F_DUPFD_CLOEXEC, 512);
		if (own == -EINVAL) own = __syscall(SYS_fcntl64, fd, F_DUPFD_CLOEXEC, 3);
		if (!r || own < 0) e = r ? own : -ENOMEM;
		else { *r = (struct range){ files, at, size, own, offset }; files = r; }
	}
	if (e) { release(at, size); return e; }
	return (long)at;
}
/* What the shared files in a range hold goes to them; `end` also forgets them there. */
static long files_in(char *at, size_t size, int end)
{
	long e = 0;
	for (struct range **p = &files; *p;) {
		struct range *r = *p;
		char *from = at > r->at ? at : r->at, *to = at + size < r->at + r->size ? at + size : r->at + r->size;
		if (from >= to) { p = &r->next; continue; }
		long w = write_back(r, from - r->at, to - from);
		if (w && !e) e = w;
		if (!end) { p = &r->next; continue; }
		size_t left = from - r->at, right = r->at + r->size - to;
		if (left && right) {
			struct range *n = record();
			long fd = __syscall(SYS_fcntl64, r->fd, F_DUPFD_CLOEXEC, 3);
			if (n && fd >= 0) { *n = (struct range){ r->next, to, right, fd, r->offset + (to - r->at) }; r->next = n; }
			r->size = left; p = &r->next;
		} else if (left) { r->size = left; p = &r->next; }
		else if (right) { r->offset += to - r->at; r->at = to; r->size = right; p = &r->next; }
		else { __syscall(SYS_close, r->fd); drop(p); }
	}
	return e;
}
hidden long __ure_munmap(char *at, size_t size)
{
	if (((uintptr_t)at & PAGE - 1) || !size) return -EINVAL;
	size = (size + PAGE - 1) & -PAGE;
	files_in(at, size, 1);
	return release(at, size);
}
hidden long __ure_msync(char *at, size_t size) { return ((uintptr_t)at & PAGE - 1) ? -EINVAL : files_in(at, size, 0); }
hidden void __ure_memory_end(void) { if (files) files_in(0, SIZE_MAX, 0); }
hidden long __ure_mremap(char *at, size_t old, size_t new, int flags, char *where)
{
	if (((uintptr_t)at & PAGE - 1) || !new || flags & ~(MREMAP_MAYMOVE | MREMAP_FIXED)) return -EINVAL;
	old = (old + PAGE - 1) & -PAGE; new = (new + PAGE - 1) & -PAGE;
	for (struct range *r = files; r; r = r->next) if (at < r->at + r->size && at + old > r->at) return -EINVAL;
	if (!(flags & MREMAP_FIXED)) {
		if (new <= old) { if (new < old) release(at + new, old - new); return (long)at; }
		if (claim(at + old, new - old)) { memset(at + old, 0, new - old); return (long)at; }
		if (!(flags & MREMAP_MAYMOVE)) return -ENOMEM;
	}
	char *to = flags & MREMAP_FIXED ? (char *)__ure_mmap(where, new, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON | MAP_FIXED, -1, 0) : pages(new, 0);
	if ((unsigned long)to > -4096UL) return (long)to;
	if (!to) return -ENOMEM;
	memcpy(to, at, old < new ? old : new);
	release(at, old);
	return (long)to;
}
