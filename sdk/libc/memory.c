/* Files in memory. WebAssembly has no pages to map, so these are copies: a private one stays one, and a shared one is written
   back by msync, munmap and exit. Programs therefore do not see each other's changes before that. Within what is mapped, MAP_FIXED
   puts new contents in place, which is how virtual machines reserve addresses and later use them. */
#include <malloc.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

enum { PAGE = 65536 };
/* What a reserved page of nobody holds: zeros, or what was left there, which nobody may see. */
enum { ZEROS, LEFT, USED };
/* `pages` says that of each page, for what was reserved with PROT_NONE: virtual machines reserve far more than they use, and
   clearing takes time. */
struct map { struct map *next; char *at; size_t size; int fd, anonymous; off_t offset; unsigned char *pages; };
static struct map *maps;

static struct map **find(const void *at) {
  for (struct map **m = &maps; *m; m = &(*m)->next) if ((const char *)at >= (*m)->at && (const char *)at < (*m)->at + (*m)->size) return m;
  return NULL;
}
/* The program may use these from now on. `fresh`: what they held is gone. */
static void hand_out(struct map *m, char *at, size_t size, int fresh) {
  if (!m->pages) { if (fresh) memset(at, 0, size); return; }
  for (size_t i = (at - m->at) / PAGE, end = (at - m->at + size + PAGE - 1) / PAGE; i < end; i++) {
    if (m->pages[i] == LEFT || (fresh && m->pages[i] == USED)) memset(m->at + i * PAGE, 0, PAGE);
    m->pages[i] = USED;
  }
}
/* What lies behind the end of the file is lost, as everywhere. */
static int write_back(struct map *m, size_t from, size_t n) {
  struct stat s;
  if (m->fd < 0) return 0;
  if (fstat(m->fd, &s) < 0) return -1;
  size_t end = s.st_size > m->offset ? s.st_size - m->offset : 0;
  if (n > m->size - from) n = m->size - from;
  for (; from < end && n;) {
    ssize_t w = pwrite(m->fd, m->at + from, n < end - from ? n : end - from, m->offset + from);
    if (w <= 0) return -1;
    from += w; n -= w;
  }
  return 0;
}
static void write_all_back(void) { for (struct map *m = maps; m; m = m->next) write_back(m, 0, m->size); }

/* What a file holds from `offset`, behind which there are zeros. */
static ssize_t fill(char *at, size_t size, int fd, off_t offset) {
  ssize_t n = 0;
  for (size_t have = 0; have < size && (n = pread(fd, at + have, size - have, offset + have)) > 0;) have += n;
  return n;
}
void *mmap(void *where, size_t size, int prot, int flags, int fd, off_t offset) {
  static int registered;
  int anonymous = flags & MAP_ANONYMOUS, keep = (flags & MAP_TYPE) != MAP_PRIVATE && !anonymous && prot & PROT_WRITE;
  if (!size || offset % PAGE || offset < 0 || (flags & MAP_FIXED && (uintptr_t)where % PAGE)) { errno = EINVAL; return MAP_FAILED; }
  if (prot & PROT_EXEC) { errno = ENOTSUP; return MAP_FAILED; }
  if (!anonymous) {
    int mode = fcntl(fd, F_GETFL);
    if (mode < 0) return MAP_FAILED;
    mode &= O_ACCMODE;
    if (mode == O_WRONLY || (keep && mode != O_RDWR)) { errno = EACCES; return MAP_FAILED; }
  }
  if (size > SIZE_MAX - PAGE) { errno = ENOMEM; return MAP_FAILED; }
  size_t whole = (size + PAGE - 1) / PAGE * PAGE;
  if (flags & MAP_FIXED) {
    /* Only a private part of something mapped can be replaced: elsewhere there is the program's own memory. */
    struct map **p = find(where);
    if (!p || keep || (*p)->fd >= 0 || whole > (size_t)((*p)->at + (*p)->size - (char *)where)) { errno = ENOTSUP; return MAP_FAILED; }
    if (prot == PROT_NONE && anonymous && (*p)->pages) {
      unsigned char *page = (*p)->pages + ((char *)where - (*p)->at) / PAGE;
      for (size_t i = 0; i < whole / PAGE; i++) if (page[i] == USED) page[i] = LEFT;
      return where;
    }
    hand_out(*p, where, whole, 1);
    if (!anonymous && fill(where, size, fd, offset) < 0) return MAP_FAILED;
    return where;
  }
  struct map *m = malloc(sizeof *m);
  /* Memory that was never used is all zeros, which saves clearing the large reservations of virtual machines. */
  char *end = (char *)(__builtin_wasm_memory_size(0) * PAGE), *at = m ? aligned_alloc(PAGE, whole) : NULL;
  if (!at) { free(m); errno = ENOMEM; return MAP_FAILED; }
  size_t old = at >= end ? 0 : (size_t)(end - at) < whole ? (size_t)(end - at) : whole;
  unsigned char *pages = anonymous && prot == PROT_NONE ? malloc(whole / PAGE) : NULL;
  if (pages) for (size_t i = 0; i < whole / PAGE; i++) pages[i] = i * PAGE < old ? LEFT : ZEROS;
  else memset(at, 0, old);
  *m = (struct map){maps, at, whole, -1, anonymous, offset, pages};
  if (!anonymous) {
    ssize_t n = fill(at, size, fd, offset);
    if (n >= 0 && keep) n = m->fd = fcntl(fd, F_DUPFD_CLOEXEC, 3);
    if (n < 0) { int e = errno; free(at); free(m); errno = e; return MAP_FAILED; }
    if (keep && !registered) { registered = 1; atexit(write_all_back); }
  }
  maps = m;
  return at;
}
int msync(void *at, size_t n, int flags) {
  struct map **m = find(at);
  (void)flags;
  if (!m || (uintptr_t)at % PAGE) { errno = m ? EINVAL : ENOMEM; return -1; }
  return write_back(*m, (char *)at - (*m)->at, n);
}
/* Only whole maps are given back. Of others the end can go, and the rest waits. */
int munmap(void *at, size_t n) {
  struct map **p = find(at), *m;
  if ((uintptr_t)at % PAGE || !n) { errno = EINVAL; return -1; }
  if (!p) return 0;
  m = *p;
  size_t from = (char *)at - m->at;
  int r = write_back(m, from, n);
  n = (n + PAGE - 1) / PAGE * PAGE;
  if (from + n < m->size) return r;
  if (from) { m->size = from; return r; }
  if (m->fd >= 0) close(m->fd);
  *p = m->next;
  free(m->at); free(m->pages); free(m);
  return r;
}
void *mremap(void *at, size_t was, size_t size, int flags, ...) {
  struct map **p = find(at), *m;
  if (!p || (*p)->at != at || !size) { errno = EINVAL; return MAP_FAILED; }
  m = *p;
  size_t whole = (size + PAGE - 1) / PAGE * PAGE;
  (void)was;
  if (whole == m->size) return at;
  if (!(flags & MREMAP_MAYMOVE)) { errno = ENOMEM; return MAP_FAILED; }
  if (write_back(m, 0, m->size) < 0) return MAP_FAILED;
  hand_out(m, m->at, m->size, 0);
  free(m->pages); m->pages = NULL;
  char *to = aligned_alloc(PAGE, whole);
  if (!to) { errno = ENOMEM; return MAP_FAILED; }
  size_t kept = whole < m->size ? whole : m->size;
  memcpy(to, m->at, kept);
  memset(to + kept, 0, whole - kept);
  if (m->fd >= 0) for (ssize_t n; kept < whole && (n = pread(m->fd, to + kept, whole - kept, m->offset + kept)) > 0;) kept += n;
  free(m->at);
  m->at = to; m->size = whole;
  return to;
}
/* Everything can be read and written. */
int mprotect(void *at, size_t n, int prot) {
  if (prot & PROT_EXEC) { errno = ENOTSUP; return -1; }
  struct map **m = prot == PROT_NONE ? NULL : find(at);
  if (m && (*m)->pages) { size_t left = (*m)->at + (*m)->size - (char *)at; hand_out(*m, at, n < left ? n : left, 0); }
  return 0;
}
int madvise(void *at, size_t n, int advice) {
  struct map **m = find(at);
  if (!m) { errno = ENOMEM; return -1; }
  if (advice == MADV_DONTNEED && (*m)->anonymous) { size_t left = (*m)->at + (*m)->size - (char *)at; memset(at, 0, n < left ? n : left); }
  return 0;
}
int posix_madvise(void *at, size_t n, int advice) { (void)at; (void)n; (void)advice; return 0; }
/* A file without a name, which is gone when nobody has it open. */
int memfd_create(const char *name, unsigned flags) {
  char path[] = "/tmp/memfd-XXXXXX";
  (void)name;
  int fd = mkstemp(path);
  if (fd < 0) return -1;
  if (flags & MFD_CLOEXEC) fcntl(fd, F_SETFD, FD_CLOEXEC);
  unlink(path);
  return fd;
}

/* ---- The old allocators: any alignment that is a power of two, and whole pages ---- */
void *memalign(size_t alignment, size_t size) { return aligned_alloc(alignment, size); }
void *valloc(size_t size) { return aligned_alloc((size_t)sysconf(_SC_PAGESIZE), size); }
