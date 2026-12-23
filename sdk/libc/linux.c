/* Interfaces of Linux's own, on top of what URE has. */
#include "ure.h"
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <mntent.h>
#include <poll.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/inotify.h>
#include <sys/mman.h>
#include <sys/sendfile.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/sysinfo.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>

int eventfd(unsigned count, int flags) {
  int fd = result(ure_eventfd(count, flags & EFD_SEMAPHORE));
  if (fd >= 0 && flags & EFD_CLOEXEC) fcntl(fd, F_SETFD, FD_CLOEXEC);
  if (fd >= 0 && flags & EFD_NONBLOCK) fcntl(fd, F_SETFL, O_NONBLOCK);
  return fd;
}
int eventfd_read(int fd, eventfd_t *v) { return read(fd, v, 8) == 8 ? 0 : -1; }
int eventfd_write(int fd, eventfd_t v) { return write(fd, &v, 8) == 8 ? 0 : -1; }

/* epoll on top of poll. An epoll descriptor is an event counter: its number of a kind of its own tells it from a descriptor that
   was closed and whose number came back, and changes from another thread wake a waiter through it. Edge-triggered descriptors are
   reported for as long as they are ready, as if level-triggered. */
struct item { int fd, armed; uint32_t events; epoll_data_t data; };
struct set { struct set *next; int fd; ino_t ino; struct item *items; int n, room; };
static struct set *sets;
static ino_t number_of(int fd) { struct stat s; return fstat(fd, &s) < 0 ? 0 : s.st_ino; }
static struct set *set_of(int fd) {
  for (struct set **s = &sets; *s; s = &(*s)->next) {
    if ((*s)->fd != fd) continue;
    if (number_of(fd) == (*s)->ino) return *s;
    struct set *stale = *s; *s = stale->next; free(stale->items); free(stale);
    return NULL;
  }
  return NULL;
}
int epoll_create1(int flags) {
  if (flags & ~EPOLL_CLOEXEC) { errno = EINVAL; return -1; }
  struct set *s = calloc(1, sizeof *s);
  if (!s) { errno = ENOMEM; return -1; }
  if ((s->fd = eventfd(0, EFD_NONBLOCK | (flags & EPOLL_CLOEXEC ? EFD_CLOEXEC : 0))) < 0) { free(s); return -1; }
  s->ino = number_of(s->fd); s->next = sets; sets = s;
  return s->fd;
}
int epoll_create(int size) { if (size <= 0) { errno = EINVAL; return -1; } return epoll_create1(0); }
static void wake(struct set *s) { eventfd_write(s->fd, 1); }
int epoll_ctl(int fd, int op, int target, struct epoll_event *ev) {
  struct stat st;
  if (fcntl(fd, F_GETFD) < 0 || fstat(target, &st) < 0) { errno = EBADF; return -1; }
  struct set *s = set_of(fd);
  if (!s || target == fd || set_of(target)) { errno = EINVAL; return -1; }
  if (S_ISREG(st.st_mode) || S_ISDIR(st.st_mode)) { errno = EPERM; return -1; }
  struct item *it = NULL;
  for (int i = 0; i < s->n; i++) if (s->items[i].fd == target) it = &s->items[i];
  switch (op) {
  case EPOLL_CTL_ADD:
    if (it) { errno = EEXIST; return -1; }
    if (s->n == s->room) { int room = s->room ? s->room * 2 : 8; struct item *more = realloc(s->items, room * sizeof *more); if (!more) { errno = ENOMEM; return -1; } s->items = more; s->room = room; }
    it = &s->items[s->n++]; it->fd = target;
    /* fall through */
  case EPOLL_CTL_MOD:
    if (!it) { errno = ENOENT; return -1; }
    if (!ev) { errno = EFAULT; return -1; }
    it->events = ev->events; it->data = ev->data; it->armed = 1;
    break;
  case EPOLL_CTL_DEL:
    if (!it) { errno = ENOENT; return -1; }
    *it = s->items[--s->n];
    break;
  default: errno = EINVAL; return -1;
  }
  wake(s);
  return 0;
}
static long long now_ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000LL + t.tv_nsec / 1000000; }
int epoll_wait(int fd, struct epoll_event *out, int most, int timeout) {
  struct set *s = set_of(fd);
  if (!s) { errno = fcntl(fd, F_GETFD) < 0 ? EBADF : EINVAL; return -1; }
  if (most <= 0) { errno = EINVAL; return -1; }
  long long end = timeout < 0 ? -1 : now_ms() + timeout;
  for (;;) {
    /* What is watched now; the set may change while this waits. */
    struct pollfd *p = malloc((s->n + 1) * sizeof *p);
    int *fds = malloc((s->n + 1) * sizeof *fds), n = 0;
    if (!p || !fds) { free(p); free(fds); errno = ENOMEM; return -1; }
    for (int i = 0; i < s->n; i++) if (s->items[i].armed) {
      uint32_t e = s->items[i].events;
      p[n] = (struct pollfd){s->items[i].fd, (e & EPOLLIN ? POLLIN : 0) | (e & EPOLLOUT ? POLLOUT : 0) | (e & EPOLLPRI ? POLLPRI : 0), 0}; fds[n++] = s->items[i].fd;
    }
    p[n] = (struct pollfd){s->fd, POLLIN, 0};
    int left = end < 0 ? -1 : (int)(end > now_ms() ? end - now_ms() : 0), r = poll(p, n + 1, left), found = 0;
    if (r < 0) { free(p); free(fds); return -1; }
    if (p[n].revents & POLLIN) { eventfd_t v; eventfd_read(s->fd, &v); }
    for (int i = 0; i < n && found < most; i++) {
      if (!p[i].revents) continue;
      struct item *it = NULL;
      for (int j = 0; j < s->n; j++) if (s->items[j].fd == fds[i]) it = &s->items[j];
      if (!it || !it->armed) continue;
      /* A descriptor that was closed is no longer in the set. */
      if (p[i].revents & POLLNVAL) { *it = s->items[--s->n]; continue; }
      uint32_t e = (p[i].revents & POLLIN ? EPOLLIN : 0) | (p[i].revents & POLLOUT ? EPOLLOUT : 0) | (p[i].revents & POLLPRI ? EPOLLPRI : 0) | (p[i].revents & POLLERR ? EPOLLERR : 0) | (p[i].revents & POLLHUP ? EPOLLHUP : 0);
      e &= it->events | EPOLLERR | EPOLLHUP;
      if (!e) continue;
      out[found++] = (struct epoll_event){e, it->data};
      if (it->events & EPOLLONESHOT) it->armed = 0;
    }
    free(p); free(fds);
    if (found || (end >= 0 && now_ms() >= end)) return found;
  }
}
int epoll_pwait(int fd, struct epoll_event *out, int most, int timeout, const sigset_t *mask) {
  sigset_t old;
  if (mask) sigprocmask(SIG_SETMASK, mask, &old);
  int r = epoll_wait(fd, out, most, timeout), e = errno;
  if (mask) sigprocmask(SIG_SETMASK, &old, NULL);
  errno = e;
  return r;
}

ssize_t sendfile(int out, int in, off_t *offset, size_t count) {
  char buf[65536];
  size_t done = 0;
  while (done < count) {
    size_t want = count - done < sizeof buf ? count - done : sizeof buf;
    ssize_t n = offset ? pread(in, buf, want, *offset) : read(in, buf, want);
    if (n <= 0) { if (n < 0 && !done) return -1; break; }
    for (ssize_t w = 0; w < n;) {
      ssize_t k = write(out, buf + w, n - w);
      if (k < 0) {
        /* What was read but not written goes back, as the kernel would not have taken it. */
        if (offset) *offset += w; else lseek(in, w - n, SEEK_CUR);
        return done + w ? (ssize_t)(done + w) : -1;
      }
      w += k;
    }
    if (offset) *offset += n;
    done += n;
  }
  return done;
}

/* WebAssembly's memory is never swapped out. */
int mincore(void *at, size_t size, unsigned char *vec) {
  size_t page = sysconf(_SC_PAGESIZE), end = __builtin_wasm_memory_size(0) * 65536;
  if ((uintptr_t)at % page) { errno = EINVAL; return -1; }
  if ((uintptr_t)at > end || size > end - (uintptr_t)at) { errno = ENOMEM; return -1; }
  memset(vec, 1, (size + page - 1) / page);
  return 0;
}

FILE *setmntent(const char *path, const char *mode) { return fopen(path, mode); }
int endmntent(FILE *f) { if (f) fclose(f); return 1; }
/* Fields are separated by spaces or tabs; within them \040, \011, \012 and \134 stand for a space, a tab, a newline and \. */
static char *field(char **at) {
  char *s = *at + strspn(*at, " \t"), *from = s, *to = s;
  if (!*s) return NULL;
  for (; *from && *from != ' ' && *from != '\t'; from++) {
    if (*from == '\\' && from[1] >= '0' && from[1] <= '3' && from[2] >= '0' && from[2] <= '7' && from[3] >= '0' && from[3] <= '7') { *to++ = (from[1] - '0') * 64 + (from[2] - '0') * 8 + from[3] - '0'; from += 3; }
    else *to++ = *from;
  }
  *at = *from ? from + 1 : from;
  *to = 0;
  return s;
}
struct mntent *getmntent_r(FILE *f, struct mntent *m, char *line, int size) {
  for (;;) {
    if (!fgets(line, size, f)) return NULL;
    size_t n = strlen(line);
    if (n && line[n - 1] == '\n') line[--n] = 0;
    else if (!feof(f)) { int c; while ((c = getc(f)) != EOF && c != '\n') {} errno = ERANGE; return NULL; }
    char *at = line + strspn(line, " \t");
    if (*at == '#' || !*at) continue;
    if (!(m->mnt_fsname = field(&at)) || !(m->mnt_dir = field(&at)) || !(m->mnt_type = field(&at))) continue;
    if (!(m->mnt_opts = field(&at))) m->mnt_opts = "";
    char *freq = field(&at), *pass = freq ? field(&at) : NULL;
    m->mnt_freq = freq ? atoi(freq) : 0; m->mnt_passno = pass ? atoi(pass) : 0;
    return m;
  }
}
struct mntent *getmntent(FILE *f) { static struct mntent m; static char line[4096]; return getmntent_r(f, &m, line, sizeof line); }
char *hasmntopt(const struct mntent *m, const char *opt) {
  size_t n = strlen(opt);
  for (char *o = m->mnt_opts; o && *o; o = strchr(o, ',') ? strchr(o, ',') + 1 : NULL) if (!strncmp(o, opt, n) && (!o[n] || o[n] == ',' || o[n] == '=')) return o;
  return NULL;
}

/* Files in URE have no extended attributes, and cannot be given any. */
static int no_attributes_fd(int fd) { errno = fcntl(fd, F_GETFD) < 0 ? EBADF : ENOTSUP; return -1; }
static int no_attributes(const char *path) { struct stat s; if (stat(path, &s) == 0) errno = ENOTSUP; return -1; }
ssize_t getxattr(const char *p, const char *n, void *v, size_t s) { (void)n; (void)v; (void)s; return no_attributes(p); }
ssize_t lgetxattr(const char *p, const char *n, void *v, size_t s) { return getxattr(p, n, v, s); }
ssize_t fgetxattr(int fd, const char *n, void *v, size_t s) { (void)n; (void)v; (void)s; return no_attributes_fd(fd); }
int setxattr(const char *p, const char *n, const void *v, size_t s, int f) { (void)n; (void)v; (void)s; (void)f; return no_attributes(p); }
int lsetxattr(const char *p, const char *n, const void *v, size_t s, int f) { return setxattr(p, n, v, s, f); }
int fsetxattr(int fd, const char *n, const void *v, size_t s, int f) { (void)n; (void)v; (void)s; (void)f; return no_attributes_fd(fd); }
/* An empty list is the truth. */
ssize_t listxattr(const char *p, char *l, size_t s) { (void)l; (void)s; struct stat st; return stat(p, &st) < 0 ? -1 : 0; }
ssize_t llistxattr(const char *p, char *l, size_t s) { return listxattr(p, l, s); }
ssize_t flistxattr(int fd, char *l, size_t s) { (void)l; (void)s; return fcntl(fd, F_GETFD) < 0 ? -1 : 0; }
int removexattr(const char *p, const char *n) { (void)n; return no_attributes(p); }
int lremovexattr(const char *p, const char *n) { return removexattr(p, n); }
int fremovexattr(int fd, const char *n) { (void)n; return no_attributes_fd(fd); }

/* URE cannot tell programs when files change; they have to look again, as without inotify on Linux. */
int inotify_init1(int flags) { (void)flags; errno = ENOSYS; return -1; }
int inotify_init(void) { return inotify_init1(0); }
int inotify_add_watch(int fd, const char *path, uint32_t mask) { (void)path; (void)mask; errno = fcntl(fd, F_GETFD) < 0 ? EBADF : EINVAL; return -1; }
int inotify_rm_watch(int fd, int wd) { (void)wd; errno = fcntl(fd, F_GETFD) < 0 ? EBADF : EINVAL; return -1; }

/* As the files in /proc say, which is what `free` and `top` ask for. */
static unsigned long long in_kb(const char *text, const char *name) { const char *at = strstr(text, name); return at ? strtoull(at + strlen(name), 0, 10) : 0; }
int ure_machine(struct sysinfo *i) {
  char text[2048];
  struct { const char *path; ssize_t n; } files[] = {{"/proc/meminfo", 0}, {"/proc/uptime", 0}, {"/proc/loadavg", 0}};
  memset(i, 0, sizeof *i);
  i->mem_unit = 65536;
  for (int f = 0; f < 3; f++) {
    int fd = open(files[f].path, O_RDONLY | O_CLOEXEC);
    ssize_t n = fd < 0 ? -1 : read(fd, text, sizeof text - 1);
    if (fd >= 0) close(fd);
    if (n < 0) return -1;
    text[n] = 0;
    if (!f) {
      i->totalram = in_kb(text, "MemTotal:") / 64; i->freeram = in_kb(text, "MemFree:") / 64;
      i->totalswap = in_kb(text, "SwapTotal:") / 64; i->freeswap = in_kb(text, "SwapFree:") / 64;
    } else if (f == 1) i->uptime = strtol(text, 0, 10);
    else {
      char *at = text;
      for (int l = 0; l < 3; l++) i->loads[l] = strtod(at, &at) * 65536;
      if ((at = strchr(at, '/'))) i->procs = strtoul(at + 1, 0, 10);
    }
  }
  return 0;
}

/* For everyone else the memory is what a program can grow to: they set aside a part of it, or collect garbage by it. */
int sysinfo(struct sysinfo *i) {
  if (ure_machine(i) < 0) return -1;
  i->totalram = sysconf(_SC_PHYS_PAGES); i->freeram = sysconf(_SC_AVPHYS_PAGES);
  return 0;
}

/* There is one file system. The only number for its size is how much the browser lets URE store. */
static int space(struct statvfs *v) {
  unsigned long long sizes[2] = {0, 0};
  ure_space(sizes);
  memset(v, 0, sizeof *v);
  v->f_bsize = v->f_frsize = 4096; v->f_namemax = 255;
  v->f_blocks = sizes[0] / 4096; v->f_bfree = v->f_bavail = sizes[1] / 4096;
  return 0;
}
int statvfs(const char *restrict path, struct statvfs *restrict v) { struct stat s; return stat(path, &s) < 0 ? -1 : space(v); }
int fstatvfs(int fd, struct statvfs *v) { struct stat s; return fstat(fd, &s) < 0 ? -1 : space(v); }

/* Every thread runs on the one processor there is. */
int sched_getcpu(void) { return 0; }
/* All four, as the C library's own come together and count the memory wrongly. */
long get_phys_pages(void) { return sysconf(_SC_PHYS_PAGES); }
long get_avphys_pages(void) { return sysconf(_SC_AVPHYS_PAGES); }
int get_nprocs(void) { return 1; }
int get_nprocs_conf(void) { return 1; }
