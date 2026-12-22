/* What an ordinary user may not do, `/dev`, and options of sockets. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <sys/wait.h>
#include <unistd.h>
#define TRY(e) ({ errno = 0; long r_ = (e); printf("%s: %ld %d\n", #e, r_, r_ < 0 ? errno : 0); fflush(stdout); r_; })
#define SET(s, level, name, value) ({ int v_ = value; setsockopt(s, level, name, &v_, sizeof v_); })
#define GET(s, level, name) ({ int v_ = -1; socklen_t l_ = sizeof v_; getsockopt(s, level, name, &v_, &l_) ? -1 : v_; })

static void limits(const char *who) { static const int all[] = {RLIMIT_FSIZE, RLIMIT_CORE, RLIMIT_NOFILE}; for (int i = 0; i < 3; i++) { struct rlimit l; getrlimit(all[i], &l); printf("%s %d: %llu %llu\n", who, i, (unsigned long long)l.rlim_cur, (unsigned long long)l.rlim_max); } fflush(stdout); }

int main(int argc, char **argv) {
  if (argc > 1) { limits("another program"); return 0; }
  int st; gid_t none = 0;
  TRY(setuid(0)); TRY(setgid(0)); TRY(setgroups(0, &none)); TRY(setuid(getuid())); TRY(setresuid(-1, 0, -1)); TRY(chroot("/")); TRY(sethostname("x", 1));
  if (!vfork()) { errno = 0; int r = setuid(0); _exit(r < 0 && errno == EPERM ? 7 : errno); } wait(&st); printf("in a child: %d\n", WEXITSTATUS(st));

  static const char *devices[] = {"null", "zero", "full", "random", "urandom", "tty"}; char p[64], b[64]; struct stat s;
  TRY(chdir("/dev")); puts(getcwd(b, sizeof b));
  for (int i = 0; i < 6; i++) { snprintf(p, sizeof p, "/dev/%s", devices[i]); int r = lstat(p, &s); printf("%s %d %o %d,%d\n", p, r, s.st_mode, major(s.st_rdev), minor(s.st_rdev)); }
  static const char *links[] = {"fd", "stdin", "stdout", "stderr"};
  for (int i = 0; i < 4; i++) { ssize_t n = readlink(links[i], b, sizeof b); printf("%s -> %.*s, a link: %d\n", links[i], (int)n, b, !lstat(links[i], &s) && S_ISLNK(s.st_mode)); }
  int found = 0; DIR *d = opendir("."); for (struct dirent *e; d && (e = readdir(d));) { for (int i = 0; i < 6; i++) found += !strcmp(e->d_name, devices[i]) && e->d_type == DT_CHR; for (int i = 0; i < 4; i++) found += !strcmp(e->d_name, links[i]) && e->d_type == DT_LNK; } printf("listed %d\n", found);
  int f = open("full", O_RDWR); TRY(write(f, "x", 1)); TRY(read(f, b, 4)); printf("%d %d\n", b[0], b[3]); close(f); TRY(open("/dev/nothing", O_RDONLY)); TRY(stat("/dev/null/x", &s));
  TRY(open("/dev/made", O_CREAT | O_WRONLY, 0600)); TRY(mkdir("/dev/made", 0700));

  int u = socket(AF_INET, SOCK_DGRAM, 0), six = socket(AF_INET6, SOCK_DGRAM, 0), four = socket(AF_INET, SOCK_DGRAM, 0);
  TRY(SET(u, SOL_SOCKET, SO_RCVBUF, 10000)); TRY(GET(u, SOL_SOCKET, SO_RCVBUF)); TRY(SET(u, SOL_SOCKET, SO_SNDBUF, 8192)); TRY(GET(u, SOL_SOCKET, SO_SNDBUF)); TRY(SET(u, SOL_SOCKET, SO_RCVBUF, 1)); TRY(GET(u, SOL_SOCKET, SO_RCVBUF)); TRY(SET(u, SOL_SOCKET, SO_SNDBUF, 1)); TRY(GET(u, SOL_SOCKET, SO_SNDBUF));
  TRY(SET(u, IPPROTO_IP, IP_MULTICAST_TTL, 300)); TRY(SET(u, IPPROTO_IP, IP_TTL, 0)); TRY(SET(u, IPPROTO_IP, IP_TTL, 9)); TRY(GET(u, IPPROTO_IP, IP_TTL)); TRY(GET(four, IPPROTO_IP, IP_TTL)); TRY(GET(four, IPPROTO_IP, IP_MULTICAST_TTL)); TRY(GET(four, IPPROTO_IP, IP_MULTICAST_LOOP)); TRY(GET(six, IPPROTO_IPV6, IPV6_UNICAST_HOPS));
  struct in_addr m = {inet_addr("224.0.0.2")}; TRY(setsockopt(u, IPPROTO_IP, IP_MULTICAST_IF, &m, sizeof m)); m.s_addr = htonl(INADDR_LOOPBACK); TRY(setsockopt(u, IPPROTO_IP, IP_MULTICAST_IF, &m, sizeof m));

  /* One port for both families, if the socket for IPv6 leaves IPv4 alone. */
  for (int only = 0; only < 2; only++) for (int kind = SOCK_STREAM; kind <= SOCK_DGRAM; kind++) {
    struct sockaddr_in6 a = {.sin6_family = AF_INET6}; struct sockaddr_in c = {.sin_family = AF_INET}; socklen_t l = sizeof a; int x = socket(AF_INET6, kind, 0), y = socket(AF_INET, kind, 0), z = socket(AF_INET, kind, 0);
    printf("only %d, kind %d: %d", only, kind, SET(x, IPPROTO_IPV6, IPV6_V6ONLY, only)); printf(" %d", bind(x, (void *)&a, sizeof a)); getsockname(x, (void *)&a, &l); c.sin_port = a.sin6_port;
    if (kind == SOCK_STREAM) { listen(x, 5); printf(", by IPv4 %d", connect(z, (void *)&c, sizeof c)); } printf(", beside it %d\n", bind(y, (void *)&c, sizeof c)); close(x); close(y); close(z);
  }
  /* Limits hold for those started later too, and what was given up does not come back. */
  struct rlimit l = {5000, 9000}; TRY(setrlimit(RLIMIT_FSIZE, &l)); l = (struct rlimit){0, 0}; TRY(setrlimit(RLIMIT_CORE, &l)); l = (struct rlimit){40, 64}; TRY(setrlimit(RLIMIT_NOFILE, &l)); limits("own"); fflush(stdout);
  if (!vfork()) { execl("/proc/self/exe", argv[0], "again", (char *)0); _exit(9); } wait(&st); printf("%d\n", WEXITSTATUS(st));
  l.rlim_max = 65; TRY(setrlimit(RLIMIT_NOFILE, &l)); l = (struct rlimit){9, 8}; TRY(setrlimit(RLIMIT_NOFILE, &l)); l = (struct rlimit){64, 64}; TRY(setrlimit(RLIMIT_NOFILE, &l)); TRY(setrlimit(99, &l));
  int last = -1; for (int n; (n = dup(1)) >= 0;) last = n; printf("%d %d\n", last, errno == EMFILE);
  return 0;
}
