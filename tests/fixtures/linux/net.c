/* A client of the outside, written as for any Linux: names, TCP, and what fails. Prints what it finds. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
static int to(const char *name, const char *port, int flags) {
  struct addrinfo hints = {.ai_socktype = SOCK_STREAM}, *a;
  int e = getaddrinfo(name, port, &hints, &a), s;
  if (e) { printf("%s: %s\n", name, gai_strerror(e)); return -1; }
  char text[64]; getnameinfo(a->ai_addr, a->ai_addrlen, text, sizeof text, 0, 0, NI_NUMERICHOST); printf("%s is %s\n", name, text);
  s = socket(a->ai_family, a->ai_socktype | flags, a->ai_protocol);
  if (connect(s, a->ai_addr, a->ai_addrlen) && errno != EINPROGRESS) { printf("connect: %s\n", strerror(errno)); close(s); s = -1; }
  freeaddrinfo(a); return s;
}
static void get(int s, const char *path) {
  char q[200], b[70000]; long n, all = 0; unsigned sum = 0;
  dprintf(s, "GET %s HTTP/1.0\r\nHost: test.example\r\n\r\n", path);
  while ((n = read(s, b, sizeof b)) > 0) { for (long i = 0; i < n; i++) sum = sum * 31 + (unsigned char)b[i]; all += n; }
  (void)q; printf("%s: %ld bytes, %08x, %s\n", path, all, sum, n ? strerror(errno) : "end"); close(s);
}
int main(int c, char **v) {
  int s = to("test.example", "80", 0); if (s >= 0) get(s, "/small");
  s = to("test.example", "http", 0); if (s >= 0) get(s, "/large");
  s = to("test.example", "80", SOCK_NONBLOCK);
  struct pollfd p = {s, POLLOUT, 0}; int e = -1, r = poll(&p, 1, 10000); socklen_t len = sizeof e; getsockopt(s, SOL_SOCKET, SO_ERROR, &e, &len);
  printf("poll %d, writable %d, error %d\n", r, !!(p.revents & POLLOUT), e); fcntl(s, F_SETFL, 0); get(s, "/small");
  s = to("192.0.2.9", "1", 0); char b[1]; if (s >= 0) { r = read(s, b, 1); printf("refused: %d %s\n", r, strerror(errno)); close(s); }
  to("none.example", "80", 0);
  s = socket(AF_INET6, SOCK_STREAM, 0); struct sockaddr_in6 six = {.sin6_family = AF_INET6, .sin6_port = htons(80)}; inet_pton(AF_INET6, "2001:db8::1", &six.sin6_addr);
  r = connect(s, (void *)&six, sizeof six); printf("IPv6: %d %s\n", r, strerror(errno));
  return 0;
}
