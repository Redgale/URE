/* Descriptors that processes hand to each other through sockets. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

static ssize_t give(int s, const char *text, int n, const int *fds) {
  char c[CMSG_SPACE(8 * sizeof(int))] = {0}; struct iovec v = {(void *)text, strlen(text)}; struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1};
  if (n) { m.msg_control = c; m.msg_controllen = CMSG_SPACE(n * sizeof(int)); struct cmsghdr *h = CMSG_FIRSTHDR(&m); h->cmsg_level = SOL_SOCKET; h->cmsg_type = SCM_RIGHTS; h->cmsg_len = CMSG_LEN(n * sizeof(int)); memcpy(CMSG_DATA(h), fds, n * sizeof(int)); }
  return sendmsg(s, &m, 0);
}
/* What came; the descriptors go to `fds`. */
static int take(int s, size_t room, int most, int flags, int *fds) {
  char b[256] = {0}, c[CMSG_SPACE(8 * sizeof(int))]; struct iovec v = {b, room}; struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1, .msg_control = c, .msg_controllen = most ? CMSG_LEN(most * sizeof(int)) : 0};
  ssize_t n = recvmsg(s, &m, flags); int got = 0;
  if (n < 0) { printf("  error %s\n", strerror(errno)); return 0; }
  for (struct cmsghdr *h = CMSG_FIRSTHDR(&m); h; h = CMSG_NXTHDR(&m, h)) if (h->cmsg_level == SOL_SOCKET && h->cmsg_type == SCM_RIGHTS) { got = (h->cmsg_len - CMSG_LEN(0)) / sizeof(int); memcpy(fds, CMSG_DATA(h), got * sizeof(int)); }
  printf("  %zd '%s' with %d%s%s\n", n, b, got, m.msg_flags & MSG_CTRUNC ? ", cut" : "", got && fcntl(fds[0], F_GETFD) ? ", closed on exec" : ""); fflush(stdout);
  return got;
}
static void all(int fd) { char b[99]; ssize_t n; while ((n = read(fd, b, sizeof b)) > 0) printf("  read %.*s\n", (int)n, b); }

int main(void) {
  int s[2], f[8], p[2], d; socketpair(AF_UNIX, SOCK_STREAM, 0, s);
  /* A child opens a file; the parent reads on where the child has stopped. */
  fflush(stdout);
  if (!fork()) { d = open("file", O_RDWR | O_CREAT | O_TRUNC, 0600); if (write(d, "from the child", 14) != 14) _exit(1); lseek(d, 5, SEEK_SET); give(s[1], "a file", 1, &d); close(d); unlink("file"); _exit(0); }
  wait(0); take(s[0], 99, 1, 0, f); all(f[0]); close(f[0]);

  /* One end of a pipe stays open while it is on its way. */
  if (pipe(p)) return 1; if (write(p[1], "in the pipe", 11) != 11) return 1; close(p[1]); give(s[0], "ends", 1, p); close(p[0]); take(s[1], 99, 1, MSG_CMSG_CLOEXEC, f); all(f[0]); close(f[0]);

  /* Which bytes the descriptors come with. */
  d = open("/dev/null", O_RDWR); int two[] = {d, d};
  give(s[0], "plain ", 0, 0); give(s[0], "first", 1, two); give(s[0], "second", 2, two); give(s[0], "rest", 0, 0);
  for (int i = 0; i < 3; i++) for (int n = take(s[1], 99, 8, 0, f); n; n--) close(f[n - 1]);
  give(s[0], "halves", 1, two); for (int n = take(s[1], 3, 8, 0, f); n; n--) close(f[n - 1]); take(s[1], 99, 8, 0, f);
  give(s[0], "too many", 2, two); for (int n = take(s[1], 99, 1, 0, f); n; n--) close(f[n - 1]);
  give(s[0], "nobody asks", 1, two); take(s[1], 99, 0, 0, f);
  give(s[0], "read", 1, two); char b[9]; printf("  read %zd\n", read(s[1], b, 9)); printf("  nothing %d\n", take(s[1], 9, 1, MSG_DONTWAIT, f));
  d = 99; printf("  wrong %zd", give(s[0], "x", 1, &d)); printf(" %s\n", strerror(errno));

  /* A socket that listens, for a child that accepts; and a connection. */
  int l = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; socklen_t len = sizeof a; bind(l, (void *)&a, len); listen(l, 5); getsockname(l, (void *)&a, &len); fflush(stdout);
  give(s[0], "listen", 1, &l); close(l); d = socket(AF_INET, SOCK_STREAM, 0); printf("  connect %d\n", connect(d, (void *)&a, sizeof a)); fflush(stdout);
  if (!fork()) { if (take(s[1], 99, 1, 0, f) != 1) _exit(1); int c = accept(f[0], 0, 0); if (write(c, "hello from the child", 20) != 20) _exit(1); give(s[1], "and the connection", 1, &c); _exit(0); }
  wait(0); char t[99]; ssize_t n = read(d, t, 20); printf("  read %.*s\n", (int)n, t);
  take(s[0], 99, 1, 0, f); if (write(f[0], "still open", 10) != 10) return 1; n = read(d, t, 99); printf("  read %.*s\n", (int)n, t); close(f[0]); printf("  end %zd\n", read(d, t, 99));

  /* With datagrams. */
  int g[2]; printf("  datagrams %d\n", socketpair(AF_UNIX, SOCK_DGRAM, 0, g)); give(g[0], "one", 1, s); give(g[0], "two", 0, 0); if (take(g[1], 99, 1, 0, f)) close(f[0]); take(g[1], 99, 1, 0, f);

  /* Ports that several sockets share. */
  for (int kind = SOCK_STREAM; kind <= SOCK_DGRAM; kind++) for (int how = 0; how < 3; how++) {
    int option = how == 1 ? SO_REUSEADDR : SO_REUSEPORT, on = 1, x = socket(AF_INET, kind, 0), y = socket(AF_INET, kind, 0), z = socket(AF_INET, kind, 0); a.sin_port = 0; len = sizeof a;
    if (how) { setsockopt(x, SOL_SOCKET, option, &on, sizeof on); setsockopt(y, SOL_SOCKET, option, &on, sizeof on); }
    bind(x, (void *)&a, len); if (kind == SOCK_STREAM) listen(x, 9); getsockname(x, (void *)&a, &len);
    int second = bind(y, (void *)&a, len), third = bind(z, (void *)&a, len); printf("  kind %d, option %d: %d %d\n", kind, how, second, third);
    if (kind == SOCK_STREAM && how == 2) {
      listen(y, 9); int c[8]; for (int i = 0; i < 8; i++) { c[i] = socket(AF_INET, SOCK_STREAM, 0); if (connect(c[i], (void *)&a, sizeof a)) printf("  connect: %s\n", strerror(errno)); }
      fcntl(x, F_SETFL, O_NONBLOCK); fcntl(y, F_SETFL, O_NONBLOCK); int came = 0; for (int i = 0; i < 8; i++) came += (accept(x, 0, 0) >= 0) + (accept(y, 0, 0) >= 0); printf("  accepted %d\n", came); for (int i = 0; i < 8; i++) close(c[i]);
      close(x); x = socket(AF_INET, SOCK_STREAM, 0); printf("  the other one is left: %d\n", connect(x, (void *)&a, sizeof a));
    }
    if (kind == SOCK_DGRAM && how) { x = (sendto(z, "to one of them", 14, 0, (void *)&a, sizeof a), x); char t[99]; int got = (recv(x, t, 99, MSG_DONTWAIT) > 0) + (recv(y, t, 99, MSG_DONTWAIT) > 0); printf("  got by %d\n", got); }
    close(x); close(y); close(z);
  }
  return 0;
}
