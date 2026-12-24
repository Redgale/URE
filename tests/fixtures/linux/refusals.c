/* What is refused and in which order, connections that are cut off, ports of both kinds of address, and priorities. The same on Linux and in URE. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>
#define TRY(e) ({ errno = 0; long r_ = (e); printf("%s: %ld %d\n", #e, r_ > 0 ? 1 : r_, r_ < 0 ? errno : 0); fflush(stdout); r_; })
static struct sockaddr_un un(const char *p) { struct sockaddr_un a = {.sun_family = AF_UNIX}; strcpy(a.sun_path, p); return a; }
static int four(struct sockaddr_in *a, int port) { *a = (struct sockaddr_in){.sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; return socket(AF_INET, SOCK_STREAM, 0); }
static int six(struct sockaddr_in6 *a, int port, struct in6_addr at) { *a = (struct sockaddr_in6){.sin6_family = AF_INET6, .sin6_port = htons(port), .sin6_addr = at}; return socket(AF_INET6, SOCK_STREAM, 0); }
/* Two ends of a connection. */
static void ends(int *a, int *b) {
  struct sockaddr_in at; socklen_t n = sizeof at; int l = four(&at, 0);
  bind(l, (void *)&at, n); listen(l, 1); getsockname(l, (void *)&at, &n); *a = socket(AF_INET, SOCK_STREAM, 0); connect(*a, (void *)&at, n); *b = accept(l, 0, 0); close(l);
}
static void cut(int s) { struct linger l = {1, 0}; TRY(setsockopt(s, SOL_SOCKET, SO_LINGER, &l, sizeof l)); close(s); }
static void look(int s) { struct pollfd p = {s, POLLIN | POLLOUT | POLLRDHUP, 0}; poll(&p, 1, 2000); printf("events %x\n", p.revents); }
static void show(struct sockaddr_storage *a) { char t[64] = ""; int f = a->ss_family; if (f == AF_INET) inet_ntop(f, &((struct sockaddr_in *)a)->sin_addr, t, 64); else if (f == AF_INET6) inet_ntop(f, &((struct sockaddr_in6 *)a)->sin6_addr, t, 64); printf(" %d %s", f, t); }
static void whose(const char *who, int s) { struct sockaddr_storage a; socklen_t n = sizeof a; printf("%s:", who); if (!getsockname(s, (void *)&a, &n)) show(&a); n = sizeof a; if (!getpeername(s, (void *)&a, &n)) show(&a); puts(""); }
static int accepted(int l) { struct sockaddr_storage a; socklen_t n = sizeof a; int s = accept(l, (void *)&a, &n); printf("accepted:"); show(&a); printf(" %d\n", (int)n); return s; }
static void heard(int s) { struct sockaddr_storage a; socklen_t n = sizeof a; char b[4]; printf("heard %d:", (int)recvfrom(s, b, 4, 0, (void *)&a, &n)); show(&a); puts(""); }
static int reason(int s) { int e = -1; socklen_t n = sizeof e; getsockopt(s, SOL_SOCKET, SO_ERROR, &e, &n); return e; }

int main(int argc, char **argv) {
  if (argc > 1) { printf("a child's priority %d\n", getpriority(PRIO_PROCESS, 0)); return 0; }
  char b[64]; int f, s, l, x, y; signal(SIGPIPE, SIG_IGN);

  puts("-- files nobody may read");
  f = open("shut", O_CREAT | O_WRONLY, 0); close(f); mkdir("closed", 0);
  TRY(open("shut", O_RDONLY)); TRY(open("shut", O_RDONLY | O_DIRECTORY)); TRY(open("shut", O_RDONLY | O_DIRECTORY | O_NOFOLLOW)); TRY(open("shut/", O_RDONLY)); TRY(open("shut", O_RDWR | O_CREAT | O_EXCL, 0600));
  TRY(open("closed", O_RDONLY)); TRY(open("closed", O_WRONLY)); TRY(open("closed", O_RDONLY | O_CREAT | O_EXCL, 0600));
  chmod("closed", 0700); rmdir("closed"); unlink("shut");

  puts("-- a socket's mode");
  struct sockaddr_un at = un("sock"); l = socket(AF_UNIX, SOCK_STREAM, 0); TRY(bind(l, (void *)&at, sizeof at)); TRY(listen(l, 2)); s = socket(AF_UNIX, SOCK_STREAM, 0);
  chmod("sock", 0); TRY(connect(s, (void *)&at, sizeof at)); TRY(open("sock", O_RDONLY | O_DIRECTORY)); chmod("sock", 0400); TRY(connect(s, (void *)&at, sizeof at)); chmod("sock", 0200); TRY(connect(s, (void *)&at, sizeof at)); close(s); close(l); unlink("sock");
  at = un("letters"); l = socket(AF_UNIX, SOCK_DGRAM, 0); bind(l, (void *)&at, sizeof at); s = socket(AF_UNIX, SOCK_DGRAM, 0); chmod("letters", 0); TRY(sendto(s, "x", 1, 0, (void *)&at, sizeof at)); TRY(connect(s, (void *)&at, sizeof at)); chmod("letters", 0600); TRY(sendto(s, "x", 1, 0, (void *)&at, sizeof at)); close(s); close(l); unlink("letters");
  f = open("file", O_CREAT | O_WRONLY, 0600); close(f); at = un("file"); s = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(s, (void *)&at, sizeof at)); close(s); unlink("file");

  puts("-- a connection that is cut off");
  ends(&x, &y); write(y, "rest", 4); cut(y); look(x); TRY(read(x, b, 9)); TRY(read(x, b, 9)); TRY(write(x, "x", 1)); close(x);
  ends(&x, &y); cut(y); look(x); printf("reason %d\n", reason(x)); TRY(read(x, b, 9)); TRY(write(x, "x", 1)); close(x);
  ends(&x, &y); cut(y); TRY(write(x, "x", 1)); TRY(write(x, "x", 1)); close(x);
  ends(&x, &y); write(x, "unread", 6); poll(&(struct pollfd){y, POLLIN, 0}, 1, 2000); close(y); look(x); TRY(read(x, b, 9)); TRY(read(x, b, 9)); close(x);
  ends(&x, &y); close(y); look(x); TRY(read(x, b, 9)); printf("reason %d\n", reason(x)); close(x);

  puts("-- one port, two kinds of address");
  struct sockaddr_in a4; struct sockaddr_in6 a6; socklen_t n = sizeof a4; l = four(&a4, 0); bind(l, (void *)&a4, n); listen(l, 2); getsockname(l, (void *)&a4, &n); int port = ntohs(a4.sin_port);
  s = six(&a6, port, in6addr_loopback); TRY(bind(s, (void *)&a6, sizeof a6)); TRY(listen(s, 2)); x = socket(AF_INET6, SOCK_STREAM, 0); TRY(connect(x, (void *)&a6, sizeof a6)); close(x); close(s);
  s = six(&a6, port, in6addr_any); TRY(bind(s, (void *)&a6, sizeof a6)); close(s); x = four(&a4, port); TRY(bind(x, (void *)&a4, sizeof a4)); close(x);
  a4.sin_addr.s_addr = htonl(INADDR_ANY); x = socket(AF_INET, SOCK_STREAM, 0); TRY(bind(x, (void *)&a4, sizeof a4)); close(x);
  a4.sin_addr.s_addr = htonl(0x7f000002); x = socket(AF_INET, SOCK_STREAM, 0); TRY(connect(x, (void *)&a4, sizeof a4)); close(x); x = socket(AF_INET, SOCK_STREAM, 0); TRY(bind(x, (void *)&a4, sizeof a4)); close(x);
  s = six(&a6, port, in6addr_loopback); TRY(connect(s, (void *)&a6, sizeof a6)); close(s); close(l);

  puts("-- IPv4 addresses in IPv6 ones");
  l = six(&a6, 0, in6addr_any); int no = 0; setsockopt(l, IPPROTO_IPV6, IPV6_V6ONLY, &no, sizeof no); bind(l, (void *)&a6, sizeof a6); listen(l, 2); n = sizeof a6; getsockname(l, (void *)&a6, &n); port = ntohs(a6.sin6_port);
  x = four(&a4, port); TRY(connect(x, (void *)&a4, sizeof a4)); whose("client", x); y = accepted(l); whose("server", y); close(x); close(y);
  inet_pton(AF_INET6, "::ffff:127.0.0.1", &a6.sin6_addr); x = socket(AF_INET6, SOCK_STREAM, 0); TRY(connect(x, (void *)&a6, sizeof a6)); whose("client", x); y = accepted(l); whose("server", y); close(x); close(y); close(l);
  l = four(&a4, 0); bind(l, (void *)&a4, sizeof a4); listen(l, 2); n = sizeof a4; getsockname(l, (void *)&a4, &n); a6.sin6_port = a4.sin_port; x = socket(AF_INET6, SOCK_STREAM, 0); TRY(connect(x, (void *)&a6, sizeof a6)); whose("client", x); y = accepted(l); whose("server", y); close(x); close(y); close(l);
  l = socket(AF_INET6, SOCK_DGRAM, 0); a6.sin6_addr = in6addr_any; a6.sin6_port = 0; bind(l, (void *)&a6, sizeof a6); n = sizeof a6; getsockname(l, (void *)&a6, &n); four(&a4, ntohs(a6.sin6_port)); x = socket(AF_INET, SOCK_DGRAM, 0); TRY(sendto(x, "x", 1, 0, (void *)&a4, sizeof a4)); heard(l); a6.sin6_addr = in6addr_loopback; s = socket(AF_INET6, SOCK_DGRAM, 0); TRY(sendto(s, "x", 1, 0, (void *)&a6, sizeof a6)); heard(l); close(s); close(l); close(x);

  puts("-- a path spelled otherwise");
  mkdir("way", 0700); at = un("way/../sock"); l = socket(AF_UNIX, SOCK_STREAM, 0); TRY(bind(l, (void *)&at, sizeof at)); listen(l, 2); at = un("sock"); s = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(s, (void *)&at, sizeof at)); close(s); TRY(symlink("sock", "also")); at = un("./way/../also"); s = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(s, (void *)&at, sizeof at)); close(s); chmod("sock", 0); s = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(s, (void *)&at, sizeof at)); close(s); close(l); unlink("also"); unlink("sock"); rmdir("way");

  puts("-- priorities");
  printf("%d\n", getpriority(PRIO_PROCESS, 0)); TRY(setpriority(PRIO_PROCESS, 0, 5)); printf("%d %d\n", getpriority(PRIO_PROCESS, 0), getpriority(PRIO_PROCESS, getpid())); TRY(setpriority(PRIO_PROCESS, 0, 2)); errno = 0; TRY(nice(3)); TRY(getpriority(PRIO_PROCESS, 999999)); TRY(getpriority(9, 0)); TRY(setpriority(PRIO_PROCESS, 1, 5));
  fflush(stdout); pid_t c = vfork(); if (!c) { execl(argv[0], argv[0], "child", (char *)0); _exit(1); } waitpid(c, 0, 0);
  FILE *p = fopen("/proc/self/stat", "r"); int prio = 0, kind = 0; if (p && fscanf(p, "%*d %*s %*c %*d %*d %*d %*d %*d %*u %*u %*u %*u %*u %*u %*u %*d %*d %d %d", &prio, &kind) == 2) printf("/proc: %d %d\n", prio, kind); if (p) fclose(p);
  TRY(setpriority(PRIO_PROCESS, 0, 99)); printf("%d\n", getpriority(PRIO_PROCESS, 0));

  puts("-- a folder that never was");
  TRY(open("/no-such-folder/new", O_CREAT | O_RDWR, 0600)); TRY(open("/usr/no-such-folder/new", O_CREAT | O_RDWR, 0600));
  puts("-- a folder that is gone");
  char start[4096]; if (!getcwd(start, sizeof start)) return 1; mkdir("gone", 0700); if (chdir("gone")) return 1; rmdir("../gone"); TRY(getcwd(b, sizeof b) ? 0 : -1); TRY(open("new", O_CREAT | O_WRONLY, 0600)); TRY(mkdir("new", 0700)); TRY(chdir(start)); TRY(getcwd(start, sizeof start) ? 0 : -1);
  return 0;
}
