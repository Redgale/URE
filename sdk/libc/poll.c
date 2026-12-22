/* poll and select. Those of wasi-libc cannot tell that the other end of a pipe has gone, and select ignores closed descriptors. */
#include "ure.h"
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/select.h>
#include <time.h>
#include <unistd.h>
#include <wasi/api.h>

enum { READS = POLLIN | POLLRDNORM, WRITES = POLLOUT | POLLWRNORM };
static int wait(struct pollfd *p, size_t count, const struct timespec *t) {
  __wasi_subscription_t few[9], *s = few;
  size_t n = 0, done = 0;
  if (count > 4 && !(s = malloc((2 * count + 1) * sizeof *s))) return -1;
  for (size_t i = 0; i < count; i++) {
    p[i].revents = 0;
    if (p[i].fd < 0) continue;
    /* Whoever asks for nothing hears about errors. */
    if (p[i].events & READS || !(p[i].events & WRITES)) s[n++] = (__wasi_subscription_t){.userdata = i, .u = {.tag = __WASI_EVENTTYPE_FD_READ, .u.fd_read.file_descriptor = p[i].fd}};
    if (p[i].events & WRITES) s[n++] = (__wasi_subscription_t){.userdata = i, .u = {.tag = __WASI_EVENTTYPE_FD_WRITE, .u.fd_write.file_descriptor = p[i].fd}};
  }
  if (t) s[n++] = (__wasi_subscription_t){.userdata = count, .u = {.tag = __WASI_EVENTTYPE_CLOCK, .u.clock = {.id = __WASI_CLOCKID_MONOTONIC, .timeout = t->tv_sec * 1000000000ull + t->tv_nsec}}};
  if (!n) return pause();
  __wasi_event_t *e = s == few ? (__wasi_event_t[9]){0} : malloc(n * sizeof *e);
  int error = e ? __wasi_poll_oneoff(s, e, n, &done) : ENOMEM, ready = 0;
  for (size_t i = 0; !error && i < done; i++) {
    if (e[i].type == __WASI_EVENTTYPE_CLOCK) continue;
    struct pollfd *f = p + e[i].userdata;
    int gone = e[i].fd_readwrite.flags & __WASI_EVENTRWFLAGS_FD_READWRITE_HANGUP, reads = e[i].type == __WASI_EVENTTYPE_FD_READ;
    if (e[i].error) f->revents |= e[i].error == __WASI_ERRNO_BADF ? POLLNVAL : POLLERR;
    else if (!reads) f->revents |= (WRITES & f->events) | (gone ? POLLERR : 0);
    else if (!gone) f->revents |= READS & f->events;
    else if ((fcntl(f->fd, F_GETFL) & O_ACCMODE) == O_WRONLY) f->revents |= POLLERR;
    else f->revents |= POLLHUP | (e[i].fd_readwrite.nbytes ? READS & f->events : 0);
  }
  for (size_t i = 0; i < count; i++) ready += p[i].revents != 0;
  if (s != few) { free(s); free(e); }
  if (error) { errno = error; return -1; }
  return ready;
}
int poll(struct pollfd *p, nfds_t n, int ms) {
  struct timespec t = {ms / 1000, ms % 1000 * 1000000};
  return wait(p, n, ms < 0 ? NULL : &t);
}

int pselect(int n, fd_set *restrict r, fd_set *restrict w, fd_set *restrict x, const struct timespec *restrict t, const sigset_t *restrict mask) {
  if (n < 0 || (t && (t->tv_sec < 0 || t->tv_nsec < 0 || t->tv_nsec > 999999999))) { errno = EINVAL; return -1; }
  size_t reads = r ? r->__nfds : 0, all = reads + (w ? w->__nfds : 0);
  struct pollfd few[8], *p = all > 8 ? malloc(all * sizeof *p) : few;
  if (!p) return -1;
  for (size_t i = 0; i < all; i++) { int fd = i < reads ? r->__fds[i] : w->__fds[i - reads]; p[i] = (struct pollfd){fd < n ? fd : -1, i < reads ? POLLIN : POLLOUT, 0}; }
  sigset_t was;
  if (mask) sigprocmask(SIG_SETMASK, mask, &was);
  int found = wait(p, all, t), error = errno;
  if (mask) sigprocmask(SIG_SETMASK, &was, NULL);
  for (size_t i = 0; found > 0 && i < all; i++) if (p[i].revents & POLLNVAL) { found = -1; error = EBADF; }
  if (found >= 0) {
    if (r) FD_ZERO(r);
    if (w) FD_ZERO(w);
    if (x) FD_ZERO(x);
    for (size_t i = 0; i < all; i++) if (p[i].revents) FD_SET(p[i].fd, i < reads ? r : w);
  }
  if (p != few) free(p);
  errno = error;
  return found;
}
int select(int n, fd_set *restrict r, fd_set *restrict w, fd_set *restrict x, struct timeval *restrict t) {
  if (t && (t->tv_sec < 0 || t->tv_usec < 0)) { errno = EINVAL; return -1; }
  struct timespec s = t ? (struct timespec){t->tv_sec + t->tv_usec / 1000000, t->tv_usec % 1000000 * 1000} : (struct timespec){0};
  return pselect(n, r, w, x, t ? &s : NULL, NULL);
}
