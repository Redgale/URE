/* Sockets between programs of this computer, and what event loops are made of. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/time.h>
#include <sys/ioctl.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/timerfd.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <sys/time.h>
#include <unistd.h>
#define SAY(...) (printf(__VA_ARGS__), fflush(stdout))
#define TRY(e) ({ errno = 0; long r_ = (e); SAY("%s: %ld%s%s\n", #e, r_, errno ? " " : "", errno ? strerrorname(errno) : ""); r_; })
/* The two C libraries word their messages differently. */
static const char *strerrorname(int e) {
  switch (e) { case EAGAIN: return "EAGAIN"; case ECONNREFUSED: return "ECONNREFUSED"; case EADDRINUSE: return "EADDRINUSE"; case ENOENT: return "ENOENT"; case EPIPE: return "EPIPE"; case ENOTCONN: return "ENOTCONN";
    case EBADF: return "EBADF"; case EEXIST: return "EEXIST"; case EPERM: return "EPERM"; case EINVAL: return "EINVAL"; case ENOTSOCK: return "ENOTSOCK"; case EAFNOSUPPORT: return "EAFNOSUPPORT"; case EINPROGRESS: return "EINPROGRESS"; case EMSGSIZE: return "EMSGSIZE"; }
  return "another error";
}
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static void events(const char *what, int ep, int ms) {
  struct epoll_event e[8]; int n = epoll_wait(ep, e, 8, ms); SAY("%s: %d", what, n);
  for (int tag = 0; tag < 16; tag++) for (int i = 0; i < n; i++) if ((int) e[i].data.u32 == tag) SAY(" [%d%s%s%s%s]", tag, e[i].events & EPOLLIN ? " in" : "", e[i].events & EPOLLOUT ? " out" : "", e[i].events & EPOLLHUP ? " hup" : "", e[i].events & EPOLLRDHUP ? " rdhup" : "");
  SAY("\n");
}
static int add(int ep, int fd, unsigned ev, int tag) { struct epoll_event e = { ev, { .u32 = tag } }; return epoll_ctl(ep, EPOLL_CTL_ADD, fd, &e); }

static void time_limit(void)
{
	int p[2]; char c; struct timeval t = { 0, 20000 }, got = {0}; socklen_t n = sizeof got;
	socketpair(AF_UNIX, SOCK_STREAM, 0, p);
	printf("time limit: %d", setsockopt(p[0], SOL_SOCKET, SO_RCVTIMEO, &t, sizeof t)); getsockopt(p[0], SOL_SOCKET, SO_RCVTIMEO, &got, &n);
	errno = 0; int r = recv(p[0], &c, 1, 0), e = errno; int r2 = read(p[0], &c, 1), e2 = errno;
	printf(" %d ms; %d %d, %d %d\n", (int)(got.tv_usec / 1000), r, e == EAGAIN, r2, e2 == EAGAIN); close(p[0]); close(p[1]);
}
static void on_alarm(int n) { (void) n; }
static void sel(const char *what, int n, fd_set r, fd_set w, int ms) {
  struct timeval t = { ms / 1000, ms % 1000 * 1000 }; int k = select(n, &r, &w, 0, ms < 0 ? 0 : &t); SAY("%s: %d%s", what, k, k < 0 ? strerror(errno) : "");
  if (k >= 0) for (int i = 0; i < n; i++) { if (FD_ISSET(i, &r)) SAY(" r%d", i); if (FD_ISSET(i, &w)) SAY(" w%d", i); } SAY("\n");
}
static void selects(void) {
  SAY("-- select\n"); int v[2]; pipe(v); dup2(v[0], 40); dup2(v[1], 71); close(v[0]); close(v[1]); fd_set r, w, none; FD_ZERO(&r); FD_ZERO(&w); FD_ZERO(&none); FD_SET(40, &r); FD_SET(71, &w);
  sel("empty", 72, r, none, 20); sel("room", 72, r, w, -1); sel("only the first", 41, r, w, 0); write(71, "x", 1); sel("both", 72, r, w, 1000); sel("nothing asked", 0, r, w, 10);
  struct timeval from, to; gettimeofday(&from, 0); select(0, 0, 0, 0, &(struct timeval){ 0, 60000 }); gettimeofday(&to, 0); SAY("it waits: %d\n", (to.tv_sec - from.tv_sec) * 1000 + (to.tv_usec - from.tv_usec) / 1000 >= 55);
  signal(SIGALRM, on_alarm); struct itimerval soon = { { 0, 0 }, { 0, 50000 } }; setitimer(ITIMER_REAL, &soon, 0); sel("a signal", 0, none, none, 5000); signal(SIGALRM, SIG_DFL);
  char b; read(40, &b, 1); close(71); sel("the writer gone", 72, r, none, 1000); close(40); sel("closed", 72, r, none, 0); TRY(select(-1, 0, 0, 0, 0));
}
/* Timers that count only while the program computes. */
static volatile sig_atomic_t rang[32];
static void ring(int n) { rang[n]++; }
static void computing_time(void) {
  struct itimerval once = { { 0, 0 }, { 0, 60000 } }, often = { { 0, 20000 }, { 0, 20000 } }, off = { 0 }, was; struct rusage a, b;
  signal(SIGPROF, ring); signal(SIGVTALRM, ring); TRY(setitimer(ITIMER_PROF, &once, 0)); getrusage(RUSAGE_SELF, &a); usleep(150000); SAY("asleep it stands still: %d\n", rang[SIGPROF] == 0);
  getitimer(ITIMER_PROF, &was); SAY("left %d, of the others nothing: ", was.it_value.tv_usec > 0 && was.it_value.tv_usec <= 70000); getitimer(ITIMER_REAL, &was); SAY("%d\n", !was.it_value.tv_usec);
  while (!rang[SIGPROF]) getppid(); getrusage(RUSAGE_SELF, &b); long ms = (b.ru_utime.tv_sec + b.ru_stime.tv_sec - a.ru_utime.tv_sec - a.ru_stime.tv_sec) * 1000 + (b.ru_utime.tv_usec + b.ru_stime.tv_usec - a.ru_utime.tv_usec - a.ru_stime.tv_usec) / 1000; SAY("rang once after enough work: %d %d\n", rang[SIGPROF], ms >= 40);
  setitimer(ITIMER_VIRTUAL, &often, 0); while (rang[SIGVTALRM] < 3) getppid(); setitimer(ITIMER_VIRTUAL, &off, &was); SAY("and often: %d; every %d us\n", rang[SIGPROF], (int) was.it_interval.tv_usec / 1000 * 1000); TRY(setitimer(3, &off, 0));
}
int main(void) { selects(); computing_time();
	time_limit();
  char b[64]; int v[2], on = 1; socklen_t n; signal(SIGPIPE, SIG_IGN);

  SAY("-- a pair\n");
  TRY(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, v));
  TRY(send(v[0], "hello", 5, 0)); TRY(recv(v[1], b, 2, MSG_PEEK)); TRY(recv(v[1], b, 64, 0)); SAY("%.5s\n", b); TRY(recv(v[1], b, 64, MSG_DONTWAIT));
  struct iovec io[2] = { { "ab", 2 }, { "cde", 3 } }; struct msghdr m = { .msg_iov = io, .msg_iovlen = 2 }; TRY(sendmsg(v[1], &m, 0));
  char x[3], y[8]; struct iovec to[2] = { { x, 3 }, { y, 8 } }; m = (struct msghdr) { .msg_iov = to, .msg_iovlen = 2 }; TRY(recvmsg(v[0], &m, 0)); SAY("%.3s|%.2s\n", x, y);
  int left; write(v[0], "123", 3); ioctl(v[1], FIONREAD, &left); SAY("FIONREAD %d\n", left);
  TRY(shutdown(v[0], SHUT_WR)); read(v[1], b, 64); TRY(read(v[1], b, 64)); close(v[0]); TRY(send(v[1], "x", 1, MSG_NOSIGNAL)); close(v[1]);

  SAY("-- TCP\n");
  struct sockaddr_in a = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) }, p; int l = socket(AF_INET, SOCK_STREAM, 0);
  TRY(setsockopt(l, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on)); TRY(bind(l, (void *) &a, sizeof a)); TRY(listen(l, 5)); n = sizeof a; TRY(getsockname(l, (void *) &a, &n)); SAY("port %d, length %d\n", ntohs(a.sin_port) > 0, (int) n);
  int l2 = socket(AF_INET, SOCK_STREAM, 0); TRY(bind(l2, (void *) &a, sizeof a)); close(l2);
  if (fork() == 0) {
    int c = socket(AF_INET, SOCK_STREAM, 0); if (connect(c, (void *) &a, sizeof a)) _exit(1);
    write(c, "from the child", 14); shutdown(c, SHUT_WR); _exit(0);
  }
  n = sizeof p; int c = accept4(l, (void *) &p, &n, SOCK_CLOEXEC); SAY("accepted %d from %s, close on exec %d\n", c >= 0, inet_ntoa(p.sin_addr), fcntl(c, F_GETFD));
  int got = 0, r; while ((r = read(c, b + got, sizeof b - got)) > 0) got += r; SAY("%.*s\n", got, b); wait(0);
  int type; n = sizeof type; getsockopt(c, SOL_SOCKET, SO_TYPE, &type, &n); SAY("type %d\n", type == SOCK_STREAM); n = sizeof type; TRY(getsockopt(c, SOL_SOCKET, SO_ERROR, &type, &n)); SAY("error %d\n", type);
  TRY(setsockopt(c, IPPROTO_TCP, TCP_NODELAY, &on, sizeof on)); n = sizeof type; type = 0; getsockopt(c, IPPROTO_TCP, TCP_NODELAY, &type, &n); SAY("no delay %d\n", !!type); close(c);
  fcntl(l, F_SETFL, O_NONBLOCK); TRY(accept(l, 0, 0)); close(l);
  /* What is set for a socket holds for all who have it, and for those that it accepts. */
  { int l = socket(AF_INET, SOCK_STREAM, 0), v = 1, w = 77; struct sockaddr_in a = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) }; socklen_t n = sizeof a; struct linger g = { 1, 10 }; struct timeval t = { 0, 30000 };
    setsockopt(l, SOL_SOCKET, SO_KEEPALIVE, &v, sizeof v); setsockopt(l, IPPROTO_TCP, TCP_KEEPIDLE, &w, sizeof w); setsockopt(l, SOL_SOCKET, SO_LINGER, &g, sizeof g); setsockopt(l, SOL_SOCKET, SO_RCVTIMEO, &t, sizeof t);
    bind(l, (void *) &a, n); getsockname(l, (void *) &a, &n); listen(l, 5); int c = socket(AF_INET, SOCK_STREAM, 0); connect(c, (void *) &a, n); int o = accept(l, 0, 0), d = dup(o); v = w = 0; g = (struct linger) { 0, 0 };
    n = sizeof v; getsockopt(o, SOL_SOCKET, SO_KEEPALIVE, &v, &n); getsockopt(o, IPPROTO_TCP, TCP_KEEPIDLE, &w, &n); n = sizeof g; getsockopt(o, SOL_SOCKET, SO_LINGER, &g, &n); SAY("accepted with %d %d %d %d\n", v, w, g.l_onoff, g.l_linger);
    TRY(read(o, b, 1)); v = 33; setsockopt(o, IPPROTO_TCP, TCP_KEEPIDLE, &v, sizeof v); n = sizeof v; getsockopt(d, IPPROTO_TCP, TCP_KEEPIDLE, &v, &n); SAY("the copy has %d\n", v); fflush(stdout);
    if (!fork()) { v = 44; setsockopt(d, IPPROTO_TCP, TCP_KEEPIDLE, &v, sizeof v); _exit(0); } wait(0); n = sizeof v; getsockopt(o, IPPROTO_TCP, TCP_KEEPIDLE, &v, &n); SAY("a child set %d\n", v); close(d); close(o); close(c); close(l);
    o = socket(AF_INET, SOCK_STREAM, 0); n = sizeof v; getsockopt(o, SOL_SOCKET, SO_KEEPALIVE, &v, &n); SAY("a new one %d\n", v); close(o); }
  c = socket(AF_INET, SOCK_STREAM, 0); int names[] = { TCP_KEEPIDLE, TCP_KEEPINTVL, TCP_KEEPCNT, TCP_DEFER_ACCEPT, TCP_USER_TIMEOUT, TCP_NODELAY };
  for (int i = 0; i < 6; i++) { n = sizeof type; type = -1; getsockopt(c, IPPROTO_TCP, names[i], &type, &n); SAY("option %d: %d,", names[i], i < 3 ? type > 0 : type); /* Those have what the computer is set to. */ int all[] = { 5, 0, 300, 40000 }; for (int j = 0; j < 4; j++) { r = setsockopt(c, IPPROTO_TCP, names[i], &all[j], sizeof(int)); n = sizeof type; getsockopt(c, IPPROTO_TCP, names[i], &type, &n); SAY(" %d %d", r, type); } SAY("\n"); }
  char way[16] = ""; n = sizeof way; TRY(getsockopt(c, IPPROTO_TCP, TCP_CONGESTION, way, &n)); SAY("%d %d\n", (int)n, way[0] != 0); TRY(setsockopt(c, IPPROTO_TCP, TCP_CONGESTION, way, strlen(way))); TRY(setsockopt(c, IPPROTO_TCP, TCP_CONGESTION, "reno", 4)); n = sizeof way; getsockopt(c, IPPROTO_TCP, TCP_CONGESTION, way, &n); SAY("%s\n", way); TRY(setsockopt(c, IPPROTO_TCP, TCP_CONGESTION, "never", 5)); close(c);
  c = socket(AF_INET, SOCK_STREAM, 0); TRY(connect(c, (void *) &a, sizeof a)); TRY(getpeername(c, (void *) &p, &n)); close(c);
  TRY(socket(AF_APPLETALK + 90, SOCK_STREAM, 0)); type = open("/dev/null", O_RDONLY); TRY(listen(type, 1)); close(type);

  SAY("-- UDP\n");
  int u1 = socket(AF_INET, SOCK_DGRAM, 0), u2 = socket(AF_INET, SOCK_DGRAM, 0); a.sin_port = 0; bind(u1, (void *) &a, sizeof a); n = sizeof a; getsockname(u1, (void *) &a, &n);
  TRY(sendto(u2, "one", 3, 0, (void *) &a, sizeof a)); TRY(sendto(u2, "second", 6, 0, (void *) &a, sizeof a)); n = sizeof p; TRY(recvfrom(u1, b, 64, 0, (void *) &p, &n)); SAY("%.3s from %s\n", b, inet_ntoa(p.sin_addr));
  TRY(recv(u1, b, 3, MSG_TRUNC)); TRY(recv(u1, b, 3, MSG_DONTWAIT)); close(u1);
  TRY(sendto(u2, "lost", 4, 0, (void *) &a, sizeof a)); TRY(recv(u2, b, 3, MSG_DONTWAIT)); /* Only who is connected hears that nobody is there. */
  TRY(connect(u2, (void *) &a, sizeof a)); TRY(send(u2, "lost", 4, 0)); TRY(recv(u2, b, 3, 0)); TRY(send(u2, "lost", 4, 0)); n = sizeof type; TRY(getsockopt(u2, SOL_SOCKET, SO_ERROR, &type, &n)); SAY("refused %d\n", type == ECONNREFUSED); TRY(recv(u2, b, 3, MSG_DONTWAIT)); close(u2);

  SAY("-- names in the file system, and without\n");
  struct sockaddr_un s = { .sun_family = AF_UNIX, .sun_path = "sock" }, t; l = socket(AF_UNIX, SOCK_STREAM, 0); TRY(bind(l, (void *) &s, sizeof s)); listen(l, 1); SAY("there %d\n", access("sock", F_OK) == 0);
  c = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(c, (void *) &s, sizeof s)); close(c); close(l); c = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(c, (void *) &s, sizeof s)); unlink("sock"); TRY(connect(c, (void *) &s, sizeof s)); close(c);
  memset(&s.sun_path, 0, sizeof s.sun_path); strcpy(s.sun_path + 1, "ure-test-abstract"); n = offsetof(struct sockaddr_un, sun_path) + 18; l = socket(AF_UNIX, SOCK_STREAM, 0); TRY(bind(l, (void *) &s, n)); listen(l, 1);
  socklen_t tn = sizeof t; memset(&t, 0, sizeof t); getsockname(l, (void *) &t, &tn); SAY("length %d, %d %s\n", tn == n, t.sun_path[0], t.sun_path + 1); c = socket(AF_UNIX, SOCK_STREAM, 0); TRY(connect(c, (void *) &s, n)); close(c); close(l);
  struct addrinfo h = { .ai_family = AF_INET, .ai_socktype = SOCK_STREAM }, *res; if (!getaddrinfo("127.0.0.1", "80", &h, &res)) { SAY("getaddrinfo %d\n", ntohs(((struct sockaddr_in *) res->ai_addr)->sin_port)); freeaddrinfo(res); }

  SAY("-- epoll\n");
  int ep = epoll_create1(EPOLL_CLOEXEC); pipe(v); int nul = open("/dev/null", O_RDWR), zero = open("/dev/zero", O_RDONLY); TRY(add(ep, nul, EPOLLIN, 1)); TRY(add(ep, zero, EPOLLIN, 1)); close(nul); close(zero); TRY(add(ep, v[0], EPOLLIN, 1)); TRY(add(ep, v[0], EPOLLIN, 1)); TRY(epoll_ctl(ep, EPOLL_CTL_DEL, v[1], 0)); TRY(add(ep, ep, EPOLLIN, 1));
  events("nothing", ep, 0); double t0 = now(); events("20 ms", ep, 20); SAY("waited %d\n", now() - t0 >= 19); write(v[1], "abc", 3); events("level", ep, -1); events("again", ep, 0);
  struct epoll_event e = { EPOLLIN | EPOLLET, { .u32 = 2 } }; TRY(epoll_ctl(ep, EPOLL_CTL_MOD, v[0], &e)); events("edge", ep, 0); events("again", ep, 0); write(v[1], "d", 1); events("more", ep, 0);
  e.events = EPOLLIN | EPOLLONESHOT; epoll_ctl(ep, EPOLL_CTL_MOD, v[0], &e); events("once", ep, 0); events("again", ep, 0); epoll_ctl(ep, EPOLL_CTL_MOD, v[0], &e); events("armed", ep, 0);
  int s2[2]; socketpair(AF_UNIX, SOCK_STREAM, 0, s2); add(ep, s2[0], EPOLLIN | EPOLLOUT | EPOLLRDHUP, 3); events("a socket", ep, 0); struct pollfd pe = { ep, POLLIN, 0 }; TRY(poll(&pe, 1, 0));
  /* On the edge: what one end writes makes the other readable, and what is read there makes the first writable once more. */
  { int two[2]; socketpair(AF_UNIX, SOCK_STREAM, 0, two); int eq = epoll_create1(0); add(eq, two[0], EPOLLIN | EPOLLET, 8); add(eq, two[1], EPOLLOUT | EPOLLET, 9); events("writable", eq, 0); write(two[1], "abc", 3); events("written", eq, 0); events("again", eq, 0);
    write(two[1], "d", 1); events("more", eq, 0); read(two[0], b, 9); events("read", eq, 0); events("again", eq, 0); close(two[0]); events("closed", eq, 0); close(two[1]); close(eq); }
  close(s2[1]); events("its end", ep, 0); close(s2[0]); events("closed", ep, 0); e.events = EPOLLIN; epoll_ctl(ep, EPOLL_CTL_MOD, v[0], &e); read(v[0], b, 64); close(v[1]); events("the writer gone", ep, 0); close(v[0]);
  int f = open("file", O_CREAT | O_RDWR, 0600); TRY(add(ep, f, EPOLLIN, 4)); close(f); unlink("file");
  pipe(v); add(ep, v[0], EPOLLIN, 5); if (fork() == 0) { write(v[1], "x", 1); _exit(0); } events("from a child", ep, 1000); wait(0); close(v[0]); close(v[1]);

  SAY("-- timerfd\n");
  int tf = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK); uint64_t k = 0; TRY(read(tf, &k, 8)); struct itimerspec it = { { 0, 10000000 }, { 0, 20000000 } }, was; TRY(timerfd_settime(tf, 0, &it, 0)); add(ep, tf, EPOLLIN, 6);
  t0 = now(); events("timer", ep, 1000); SAY("in time %d\n", now() - t0 >= 19); usleep(55000); TRY(read(tf, &k, 8)); SAY("several %d\n", k >= 5); TRY(timerfd_gettime(tf, &was)); SAY("interval %ld\n", was.it_interval.tv_nsec);
  it = (struct itimerspec) { 0 }; timerfd_settime(tf, 0, &it, 0); read(tf, &k, 8); usleep(20000); TRY(read(tf, &k, 8));
  clock_gettime(CLOCK_MONOTONIC, &it.it_value); it.it_value.tv_sec -= 1; timerfd_settime(tf, TFD_TIMER_ABSTIME, &it, 0); events("in the past", ep, 100); TRY(read(tf, &k, 8)); close(tf);

  SAY("-- signalfd\n");
  sigset_t set; sigemptyset(&set); sigaddset(&set, SIGUSR1); sigaddset(&set, SIGCHLD); sigprocmask(SIG_BLOCK, &set, 0); int sf = signalfd(-1, &set, SFD_NONBLOCK); struct signalfd_siginfo si; add(ep, sf, EPOLLIN, 7);
  TRY(read(sf, &si, sizeof si)); raise(SIGUSR1); events("signal", ep, 1000); TRY(read(sf, &si, sizeof si)); SAY("%d from here %d\n", si.ssi_signo == SIGUSR1, si.ssi_pid == getpid());
  pid_t q = fork(); if (q == 0) _exit(9); events("child", ep, 1000); TRY(read(sf, &si, sizeof si)); SAY("%d %d status %d\n", si.ssi_signo == SIGCHLD, si.ssi_pid == q, si.ssi_status); wait(0);
  return 0;
}
