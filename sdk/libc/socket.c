/* Sockets, for connections and datagrams between programs in URE. An address becomes a name for the kernel: `host:port` or a path. */
#include "ure.h"
#include <arpa/inet.h>
#include <fcntl.h>
#include <net/if.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/utsname.h>
#include <unistd.h>
#include <wasi/api.h>

IMPORT("socket") int ure_socket(const char *unnamed, size_t n, int pair[2]);
IMPORT("bind") int ure_bind(int fd, const char *name, size_t n);
IMPORT("listen") int ure_listen(int fd, int backlog);
IMPORT("connect") int ure_connect(int fd, const char *name, size_t n);
IMPORT("accept") int ure_accept(int fd);
IMPORT("socket_error") int ure_socket_error(int fd);
IMPORT("socket_name") int ure_socket_name(int fd, int peer, char *to, size_t size);
IMPORT("datagram") int ure_datagram(const char *unnamed, size_t n);
IMPORT("send_to") int ure_send_to(int fd, const char *name, size_t n, const void *data, size_t length);
IMPORT("receive_from") int ure_receive_from(int fd, void *to, size_t length, int peek, char *name, size_t size, size_t *name_length);
enum { NAME = 4200 };

static int wrong(int e) { errno = e; return -1; }
/* What was set, to be told again. */
static struct { int fd, level, option, value; } *options;
static int kept;
static int made(int fd, int type) {
  if (fd < 0) return result(fd);
  for (int i = 0; i < kept; i++) if (options[i].fd == fd) options[i--] = options[--kept];
  if (type & SOCK_CLOEXEC) ure_close_on_exec(fd, 1);
  if (type & SOCK_NONBLOCK) fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
  return fd;
}
/* Connections, and datagrams to ports of this machine. */
static int usable(int family, int type, int protocol) {
  if (family != AF_INET && family != AF_INET6 && family != AF_UNIX) return wrong(EAFNOSUPPORT);
  int kind = type & ~(SOCK_CLOEXEC | SOCK_NONBLOCK);
  if (kind == SOCK_DGRAM && family != AF_UNIX && (!protocol || protocol == IPPROTO_UDP)) return 0;
  if (kind != SOCK_STREAM || (protocol && (family == AF_UNIX || protocol != IPPROTO_TCP))) return wrong(EPROTONOSUPPORT);
  return 0;
}
int socket(int family, int type, int protocol) {
  const char *name = family == AF_INET ? "0.0.0.0:0" : family == AF_INET6 ? "[::]:0" : "";
  if (usable(family, type, protocol) < 0) return -1;
  return made((type & ~(SOCK_CLOEXEC | SOCK_NONBLOCK)) == SOCK_DGRAM ? ure_datagram(name, strlen(name)) : ure_socket(name, strlen(name), NULL), type);
}
static int datagrams(int fd) { __wasi_fdstat_t s; return !__wasi_fd_fdstat_get(fd, &s) && s.fs_filetype == __WASI_FILETYPE_SOCKET_DGRAM; }
int socketpair(int family, int type, int protocol, int fds[2]) {
  if (usable(family, type, protocol) < 0) return -1;
  if (family != AF_UNIX) return wrong(EOPNOTSUPP);
  if (result(ure_socket("", 0, fds)) < 0) return -1;
  made(fds[0], type); made(fds[1], type);
  return 0;
}

/* Only this machine's addresses can be had. Others are reached as the kernel can (ADR 0033): not over IPv6. */
static int name_of(const struct sockaddr *a, socklen_t n, char name[NAME], int to_connect) {
  int other = to_connect ? ENETUNREACH : EADDRNOTAVAIL;
  if (n < (socklen_t)sizeof a->sa_family) return wrong(EINVAL);
  if (a->sa_family == AF_INET) {
    const struct sockaddr_in *i = (const void *)a;
    if (n < (socklen_t)sizeof *i) return wrong(EINVAL);
    uint32_t h = ntohl(i->sin_addr.s_addr);
    if (h >> 24 != 127 && h && !to_connect) return wrong(other);
    if (!h && to_connect) h = INADDR_LOOPBACK;
    return snprintf(name, NAME, "%u.%u.%u.%u:%u", h >> 24, h >> 16 & 255, h >> 8 & 255, h & 255, ntohs(i->sin_port));
  }
  if (a->sa_family == AF_INET6) {
    const struct sockaddr_in6 *i = (const void *)a;
    if (n < (socklen_t)sizeof *i) return wrong(EINVAL);
    int any = IN6_IS_ADDR_UNSPECIFIED(&i->sin6_addr);
    /* An IPv4 address in an IPv6 one, as programs with one kind of socket for both use. */
    if (IN6_IS_ADDR_V4MAPPED(&i->sin6_addr)) {
      const uint8_t *b = &i->sin6_addr.s6_addr[12];
      int none = !b[0] && !b[1] && !b[2] && !b[3];
      if (none && to_connect) b = (const uint8_t[]){127, 0, 0, 1};
      if (b[0] != 127 && !none && !to_connect) return wrong(other);
      return snprintf(name, NAME, "[::ffff:%u.%u.%u.%u]:%u", b[0], b[1], b[2], b[3], ntohs(i->sin6_port));
    }
    if (!any && !IN6_IS_ADDR_LOOPBACK(&i->sin6_addr)) return wrong(other);
    return snprintf(name, NAME, "[%s]:%u", any && !to_connect ? "::" : "::1", ntohs(i->sin6_port));
  }
  if (a->sa_family != AF_UNIX) return wrong(EAFNOSUPPORT);
  const struct sockaddr_un *u = (const void *)a;
  size_t most = n - offsetof(struct sockaddr_un, sun_path), length = n > (socklen_t)offsetof(struct sockaddr_un, sun_path) ? strnlen(u->sun_path, most) : 0;
  if (!length) return wrong(EINVAL);
  name[0] = 0;
  if (u->sun_path[0] != '/' && !getcwd(name, NAME - 120)) return -1;
  size_t at = strlen(name);
  return at + snprintf(name + at, NAME - at, "%s%.*s", at ? "/" : "", (int)length, u->sun_path);
}
static void address(const char *name, struct sockaddr *to, socklen_t *size) {
  union { struct sockaddr_in four; struct sockaddr_in6 six; struct sockaddr_un path; } a = {0};
  const char *colon = strrchr(name, ':');
  char host[64] = "";
  socklen_t n;
  if (*name == '/' || !colon) { a.path.sun_family = AF_UNIX; strncpy(a.path.sun_path, name, sizeof a.path.sun_path - 1); n = *name ? offsetof(struct sockaddr_un, sun_path) + strlen(a.path.sun_path) + 1 : offsetof(struct sockaddr_un, sun_path); }
  else if (*name == '[') { a.six.sin6_family = AF_INET6; snprintf(host, sizeof host, "%.*s", (int)(colon - name) - 2, name + 1); inet_pton(AF_INET6, host, &a.six.sin6_addr); a.six.sin6_port = htons(atoi(colon + 1)); n = sizeof a.six; }
  else { a.four.sin_family = AF_INET; snprintf(host, sizeof host, "%.*s", (int)(colon - name), name); inet_pton(AF_INET, host, &a.four.sin_addr); a.four.sin_port = htons(atoi(colon + 1)); n = sizeof a.four; }
  memcpy(to, &a, n < *size ? n : *size);
  *size = n;
}
static int tell_name(int fd, int peer, struct sockaddr *a, socklen_t *n) {
  char name[NAME];
  int length = result(ure_socket_name(fd, peer, name, sizeof name - 1));
  if (length < 0) return -1;
  name[length] = 0;
  if (a && n) address(name, a, n);
  return 0;
}
int getsockname(int fd, struct sockaddr *restrict a, socklen_t *restrict n) { return tell_name(fd, 0, a, n); }
int getpeername(int fd, struct sockaddr *restrict a, socklen_t *restrict n) { return tell_name(fd, 1, a, n); }
int bind(int fd, const struct sockaddr *a, socklen_t n) {
  char name[NAME];
  int length = name_of(a, n, name, 0);
  if (length < 0) return -1;
  /* A socket with a path shows there, as a file. */
  int file = -1;
  if (*name == '/' && (file = mknod(name, S_IFSOCK | 0777, 0)) < 0) return wrong(errno == EEXIST ? EADDRINUSE : errno);
  int r = result(ure_bind(fd, name, length));
  if (r < 0 && file >= 0) { int e = errno; unlink(name); errno = e; }
  return r;
}
int listen(int fd, int backlog) { return result(ure_listen(fd, backlog < 0 ? 0 : backlog)); }
int connect(int fd, const struct sockaddr *a, socklen_t n) {
  char name[NAME];
  /* A socket for datagrams forgets where it was connected. */
  if (a && n >= (socklen_t)sizeof a->sa_family && a->sa_family == AF_UNSPEC) return result(ure_connect(fd, "", 0));
  int length = name_of(a, n, name, 1);
  if (length < 0) return -1;
  int r = result(ure_connect(fd, name, length));
  if (r < 0 && errno == ENOENT && !access(name, F_OK)) errno = ECONNREFUSED;
  return r;
}
int accept4(int fd, struct sockaddr *restrict a, socklen_t *restrict n, int flags) {
  int c = made(ure_accept(fd), flags);
  if (c >= 0 && a && n) tell_name(c, 1, a, n);
  return c;
}
int accept(int fd, struct sockaddr *restrict a, socklen_t *restrict n) { return accept4(fd, a, n, 0); }
int shutdown(int fd, int how) {
  if (how != SHUT_RD && how != SHUT_WR && how != SHUT_RDWR) return wrong(EINVAL);
  int e = __wasi_sock_shutdown(fd, how);
  return e ? wrong(e) : 0;
}

static int would_wait(int fd, int flags, int events) {
  struct pollfd p = {.fd = fd, .events = events};
  return flags & MSG_DONTWAIT && poll(&p, 1, 0) == 0;
}
static ssize_t receive(int fd, const struct iovec *v, int n, int flags) {
  size_t have = 0, got;
  __wasi_roflags_t out;
  if (flags & ~(MSG_PEEK | MSG_WAITALL | MSG_DONTWAIT | MSG_NOSIGNAL)) return wrong(EOPNOTSUPP);
  if (would_wait(fd, flags, POLLIN)) return wrong(EAGAIN);
  for (int i = 0; i < n; i++) for (size_t at = 0; at < v[i].iov_len;) {
    __wasi_iovec_t part = {(uint8_t *)v[i].iov_base + at, v[i].iov_len - at};
    int e = __wasi_sock_recv(fd, &part, 1, flags & MSG_PEEK ? __WASI_RIFLAGS_RECV_PEEK : 0, &got, &out);
    if (e) return have ? (ssize_t)have : wrong(e);
    have += got; at += got;
    /* More only if the caller insists, or if it is there already. */
    if (!got || flags & MSG_PEEK || (at < v[i].iov_len && !(flags & MSG_WAITALL))) return have;
    if (!(flags & MSG_WAITALL) && i + 1 < n && would_wait(fd, MSG_DONTWAIT, POLLIN)) return have;
  }
  return have;
}
static ssize_t transmit(int fd, const struct iovec *v, int n, int flags) {
  size_t sent = 0;
  if (flags & ~(MSG_DONTWAIT | MSG_NOSIGNAL)) return wrong(EOPNOTSUPP);
  if (would_wait(fd, flags, POLLOUT)) return wrong(EAGAIN);
  struct sigaction quiet = {.sa_handler = SIG_IGN}, was;
  if (flags & MSG_NOSIGNAL) sigaction(SIGPIPE, &quiet, &was);
  int e = __wasi_sock_send(fd, (const __wasi_ciovec_t *)v, n, 0, &sent);
  if (flags & MSG_NOSIGNAL) sigaction(SIGPIPE, &was, NULL);
  return e ? wrong(e) : (ssize_t)sent;
}
/* One datagram, or what a connection has: in one call, with where it came from. Waiting for all of it is for connections. */
ssize_t recvfrom(int fd, void *restrict b, size_t n, int flags, struct sockaddr *restrict a, socklen_t *restrict size) {
  if (flags & MSG_WAITALL) { if (a && size) *size = 0; struct iovec v = {b, n}; return receive(fd, &v, 1, flags); }
  if (flags & ~(MSG_PEEK | MSG_DONTWAIT | MSG_NOSIGNAL)) return wrong(EOPNOTSUPP);
  if (would_wait(fd, flags, POLLIN)) return wrong(EAGAIN);
  char name[NAME];
  size_t length = 0;
  int got = result(ure_receive_from(fd, b, n, !!(flags & MSG_PEEK), name, sizeof name - 1, &length));
  if (got < 0 || !a || !size) return got;
  if (!length || length >= sizeof name) { *size = 0; return got; }
  name[length] = 0;
  address(name, a, size);
  return got;
}
ssize_t recv(int fd, void *b, size_t n, int flags) { return recvfrom(fd, b, n, flags, NULL, NULL); }
ssize_t send(int fd, const void *b, size_t n, int flags) { struct iovec v = {(void *)b, n}; return transmit(fd, &v, 1, flags); }
ssize_t sendto(int fd, const void *b, size_t n, int flags, const struct sockaddr *a, socklen_t size) {
  if (!a) return send(fd, b, n, flags);
  if (flags & ~(MSG_DONTWAIT | MSG_NOSIGNAL)) return wrong(EOPNOTSUPP);
  char name[NAME];
  int length = name_of(a, size, name, 1);
  return length < 0 ? -1 : result(ure_send_to(fd, name, length, b, n));
}
/* Descriptors cannot be sent along. Parts are gathered, so that one datagram is one call. */
ssize_t recvmsg(int fd, struct msghdr *m, int flags) {
  m->msg_controllen = 0; m->msg_flags = 0;
  size_t total = 0;
  for (size_t i = 0; i < (size_t)m->msg_iovlen; i++) total += m->msg_iov[i].iov_len;
  if (m->msg_iovlen == 1) return recvfrom(fd, m->msg_iov[0].iov_base, total, flags, m->msg_name, m->msg_name ? &m->msg_namelen : NULL);
  if (flags & MSG_WAITALL) { if (m->msg_name) m->msg_namelen = 0; return receive(fd, m->msg_iov, m->msg_iovlen, flags); }
  char *all = malloc(total ? total : 1);
  if (!all) return -1;
  ssize_t got = recvfrom(fd, all, total, flags, m->msg_name, m->msg_name ? &m->msg_namelen : NULL);
  for (size_t i = 0, at = 0; got > 0 && i < (size_t)m->msg_iovlen && at < (size_t)got; at += m->msg_iov[i++].iov_len) memcpy(m->msg_iov[i].iov_base, all + at, (size_t)got - at < m->msg_iov[i].iov_len ? (size_t)got - at : m->msg_iov[i].iov_len);
  free(all);
  return got;
}
ssize_t sendmsg(int fd, const struct msghdr *m, int flags) {
  if (m->msg_controllen) return wrong(EOPNOTSUPP);
  if (!m->msg_name) return transmit(fd, m->msg_iov, m->msg_iovlen, flags);
  size_t total = 0;
  for (size_t i = 0; i < (size_t)m->msg_iovlen; i++) total += m->msg_iov[i].iov_len;
  char *all = malloc(total ? total : 1);
  if (!all) return -1;
  for (size_t i = 0, at = 0; i < (size_t)m->msg_iovlen; at += m->msg_iov[i++].iov_len) memcpy(all + at, m->msg_iov[i].iov_base, m->msg_iov[i].iov_len);
  ssize_t sent = sendto(fd, all, total, flags, m->msg_name, m->msg_namelen);
  free(all);
  return sent;
}

/* Options about networks change nothing here, and are accepted. Time limits would, and are not. */
int setsockopt(int fd, int level, int option, const void *value, socklen_t n) {
  char name[NAME];
  if (result(ure_socket_name(fd, 0, name, sizeof name)) < 0) return -1;
  if (level == SOL_SOCKET && (option == SO_RCVTIMEO || option == SO_SNDTIMEO)) return wrong(ENOPROTOOPT);
  if (level == SOL_SOCKET && option == SO_LINGER) {
    const struct linger *l = value;
    if (n < sizeof *l) return wrong(EINVAL);
    if (result(ure_cuts(fd, l->l_onoff && !l->l_linger)) < 0) return -1;
  }
  if (n < sizeof(int)) return 0;
  int i = 0;
  while (i < kept && (options[i].fd != fd || options[i].level != level || options[i].option != option)) i++;
  if (i == kept) {
    void *more = realloc(options, (kept + 1) * sizeof *options);
    if (!more) return -1;
    options = more; kept++;
  }
  options[i].fd = fd; options[i].level = level; options[i].option = option; options[i].value = *(const int *)value;
  return 0;
}
int getsockopt(int fd, int level, int option, void *restrict value, socklen_t *restrict n) {
  char name[NAME];
  int v = 0;
  for (int i = 0; i < kept; i++) if (options[i].fd == fd && options[i].level == level && options[i].option == option) v = options[i].value;
  int length = result(ure_socket_name(fd, 0, name, sizeof name));
  if (length < 0) return -1;
  if (level == SOL_SOCKET) switch (option) {
    case SO_ERROR: v = result(ure_socket_error(fd)); break;
    case SO_TYPE: v = datagrams(fd) ? SOCK_DGRAM : SOCK_STREAM; break;
    case SO_DOMAIN: v = !length || *name == '/' ? AF_UNIX : *name == '[' ? AF_INET6 : AF_INET; break;
    case SO_PROTOCOL: v = !length || *name == '/' ? 0 : datagrams(fd) ? IPPROTO_UDP : IPPROTO_TCP; break;
    case SO_SNDBUF: case SO_RCVBUF: v = 65536; break;
  }
  memcpy(value, &v, *n < sizeof v ? *n : sizeof v);
  if (*n > sizeof v) *n = sizeof v;
  return 0;
}

/* ---- Names ---- */
int gethostname(char *to, size_t n) { if (n < 4) return wrong(ENAMETOOLONG); strcpy(to, "ure"); return 0; }
/* The one network interface: the loopback, whose index is 1 as on Linux. */
unsigned if_nametoindex(const char *name) { return strcmp(name, "lo") ? 0 : 1; }
char *if_indextoname(unsigned index, char *to) { if (index != 1) { errno = ENXIO; return NULL; } return strcpy(to, "lo"); }
struct if_nameindex *if_nameindex(void) {
  struct if_nameindex *all = calloc(2, sizeof *all);
  if (!all) return NULL;
  if (!(all[0].if_name = strdup("lo"))) { free(all); return NULL; }
  all[0].if_index = 1;
  return all;
}
void if_freenameindex(struct if_nameindex *all) { for (struct if_nameindex *i = all; i->if_index; i++) free(i->if_name); free(all); }
int uname(struct utsname *u) { *u = (struct utsname){"wasi", "ure", "0.0.0", "0.0.0", "wasm32", ""}; return 0; }

int h_errno;
static const struct { const char *name; int port; } SERVICES[] = {{"http", 80}, {"https", 443}, {"ftp", 21}, {"ssh", 22}, {"telnet", 23}, {"smtp", 25}, {"domain", 53}, {"pop3", 110}, {"ntp", 123}, {"imap", 143}, {"imaps", 993}, {"pop3s", 995}, {"echo", 7}};
static const struct { const char *name; int number; } PROTOCOLS[] = {{"ip", 0}, {"icmp", 1}, {"tcp", 6}, {"udp", 17}, {"ipv6", 41}};
#define EACH(i, list) for (size_t i = 0; i < sizeof list / sizeof *list; i++)

static int local(const char *host) {
  size_t n = strlen(host);
  return !strcasecmp(host, "localhost") || !strcmp(host, "ure") || (n > 10 && !strcasecmp(host + n - 10, ".localhost"));
}
const char *gai_strerror(int e) {
  switch (e) {
    case 0: return "Success";
    case EAI_BADFLAGS: return "Bad value for ai_flags";
    case EAI_NONAME: return "Name or service not known";
    case EAI_AGAIN: return "Temporary failure in name resolution";
    case EAI_FAIL: return "Non-recoverable failure in name resolution";
    case EAI_FAMILY: return "ai_family not supported";
    case EAI_SOCKTYPE: return "ai_socktype not supported";
    case EAI_SERVICE: return "Servname not supported for ai_socktype";
    case EAI_MEMORY: return "Memory allocation failure";
    case EAI_SYSTEM: return "System error";
    case EAI_OVERFLOW: return "Argument buffer overflow";
  }
  return "Unknown error";
}
const char *hstrerror(int e) { return e == HOST_NOT_FOUND ? "Unknown host" : e == NO_RECOVERY ? gai_strerror(EAI_FAIL) : e ? "Unknown server error" : "Resolver Error 0 (no error)"; }
void herror(const char *s) { fprintf(stderr, "%s%s%s\n", s ? s : "", s && *s ? ": " : "", hstrerror(h_errno)); }

/* The addresses of a name, asked of the servers in /etc/resolv.conf over UDP (RFC 1035). How many, or an error of getaddrinfo. */
enum { ADDRESSES = 16 };
static size_t past_name(const uint8_t *b, size_t n, size_t at) {
  while (at < n && b[at] && b[at] < 192) at += 1 + b[at];
  return at + (at < n && b[at] ? 2 : 1);
}
/* All servers are asked at once, and the first that knows is believed. */
static int ask(const struct sockaddr_in *servers, int count, const uint8_t *q, size_t size, struct in_addr *to) {
  uint8_t b[1500];
  int fd = socket(AF_INET, SOCK_DGRAM | SOCK_CLOEXEC, 0), found = EAI_AGAIN;
  if (fd < 0) return EAI_SYSTEM;
  struct pollfd p = {.fd = fd, .events = POLLIN};
  for (int attempt = 0; attempt < 3 && found == EAI_AGAIN; attempt++) {
    int sent = 0;
    for (int i = 0; i < count; i++) sent += sendto(fd, q, size, 0, (const void *)&servers[i], sizeof *servers) >= 0;
    if (!sent) break;
    for (int failed = 0; failed < sent && poll(&p, 1, 2500) == 1;) {
      ssize_t got = recv(fd, b, sizeof b, 0);
      size_t n = got < 0 ? 0 : got, at = size;
      if (n < size || b[0] != q[0] || b[1] != q[1] || !(b[2] & 128)) continue;
      int code = b[3] & 15;
      if (code && code != 3) { failed++; continue; }
      found = code ? EAI_NONAME : 0;
      for (int left = b[6] << 8 | b[7]; !code && left && found < ADDRESSES; left--) {
        at = past_name(b, n, at);
        if (at + 10 > n) break;
        int type = b[at] << 8 | b[at + 1], length = b[at + 8] << 8 | b[at + 9];
        at += 10;
        if (at + length > n) break;
        if (type == 1 && length == 4) memcpy(&to[found++], b + at, 4);
        at += length;
      }
      if (!found) found = EAI_NONAME;
      break;
    }
  }
  close(fd);
  return found;
}
static int look_up(const char *host, struct in_addr *to) {
  uint8_t q[300] = {0, 0, 1, 0, 0, 1};
  size_t n = 12;
  getentropy(q, 2);
  for (const char *s = host; *s;) {
    size_t part = strcspn(s, ".");
    if (!part || part > 63 || n + part > 270) return EAI_NONAME;
    q[n++] = part; memcpy(q + n, s, part); n += part; s += part;
    if (*s) s++;
  }
  n++; q[n + 1] = 1; q[n + 3] = 1; n += 4;
  struct sockaddr_in servers[3];
  int count = 0;
  char line[256];
  /* Names that the user gave by hand come first. */
  FILE *f = fopen("/etc/hosts", "re");
  while (f && fgets(line, sizeof line, f)) {
    char *rest, *word = strtok_r(line, " \t\n", &rest);
    struct in_addr a;
    if (!word || inet_pton(AF_INET, word, &a) != 1) continue;
    while ((word = strtok_r(NULL, " \t\n", &rest)) && *word != '#') if (!strcasecmp(word, host)) { fclose(f); *to = a; return 1; }
  }
  if (f) fclose(f);
  if (!(f = fopen("/etc/resolv.conf", "re"))) return EAI_AGAIN;
  while (count < 3 && fgets(line, sizeof line, f)) {
    char *rest, *word = strtok_r(line, " \t\n", &rest);
    struct sockaddr_in server = {.sin_family = AF_INET, .sin_port = htons(53)};
    if (!word || strcmp(word, "nameserver") || !(word = strtok_r(NULL, " \t\n", &rest)) || inet_pton(AF_INET, word, &server.sin_addr) != 1) continue;
    servers[count++] = server;
  }
  fclose(f);
  return count ? ask(servers, count, q, n, to) : EAI_AGAIN;
}
int getaddrinfo(const char *restrict host, const char *restrict service, const struct addrinfo *restrict hints, struct addrinfo **restrict out) {
  static const struct addrinfo none;
  const struct addrinfo *h = hints ? hints : &none;
  struct in_addr four = {htonl(h->ai_flags & AI_PASSIVE ? INADDR_ANY : INADDR_LOOPBACK)};
  struct in6_addr six = h->ai_flags & AI_PASSIVE ? in6addr_any : in6addr_loopback;
  struct in_addr more[ADDRESSES];
  int family = h->ai_family, port = 0, type = h->ai_socktype, many = 1, looked = 0;
  *out = NULL;
  if (!host && !service) return EAI_NONAME;
  if (family != AF_UNSPEC && family != AF_INET && family != AF_INET6) return EAI_FAMILY;
  if (type && type != SOCK_STREAM && type != SOCK_DGRAM) return EAI_SOCKTYPE;
  if (service && *service) {
    char *end;
    long p = strtol(service, &end, 10);
    if (!*end) { if (p < 0 || p > 65535) return EAI_SERVICE; port = p; }
    else {
      if (h->ai_flags & AI_NUMERICSERV) return EAI_NONAME;
      port = -1;
      EACH(i, SERVICES) if (!strcmp(SERVICES[i].name, service)) port = SERVICES[i].port;
      if (port < 0) return EAI_SERVICE;
    }
  }
  if (host) {
    if (inet_pton(AF_INET, host, &four) == 1) { if (family == AF_INET6) return EAI_NONAME; family = AF_INET; }
    else if (inet_pton(AF_INET6, host, &six) == 1) { if (family == AF_INET) return EAI_NONAME; family = AF_INET6; }
    else if (h->ai_flags & AI_NUMERICHOST) return EAI_NONAME;
    else if (!local(host)) {
      /* There is no way out over IPv6. */
      many = family == AF_INET6 && !(h->ai_flags & AI_V4MAPPED) ? EAI_NONAME : look_up(host, more);
      if (many < 0) return many;
      looked = 1;
    }
    else { four.s_addr = htonl(INADDR_LOOPBACK); six = in6addr_loopback; }
  }
  if (!looked) more[0] = four;
  /* Both are one machine with one set of ports, so whoever does not ask for the new kind gets the old one. */
  int is_six = family == AF_INET6, types[] = {SOCK_STREAM, SOCK_DGRAM};
  for (int k = 2 * many - 1; k >= 0; k--) {
    int i = k & 1;
    four = more[k / 2];
    if (looked) { six = (struct in6_addr){.s6_addr = {[10] = 255, [11] = 255}}; memcpy(&six.s6_addr[12], &four, 4); }
    if (type && type != types[i]) continue;
    if (h->ai_protocol && h->ai_protocol != (i ? IPPROTO_UDP : IPPROTO_TCP)) continue;
    struct { struct addrinfo info; union { struct sockaddr_in four; struct sockaddr_in6 six; } a; char name[]; } *r = calloc(1, sizeof *r + (host ? strlen(host) : 0) + 1);
    if (!r) { freeaddrinfo(*out); return EAI_MEMORY; }
    r->info = (struct addrinfo){.ai_flags = h->ai_flags, .ai_family = is_six ? AF_INET6 : AF_INET, .ai_socktype = types[i], .ai_protocol = i ? IPPROTO_UDP : IPPROTO_TCP, .ai_addrlen = is_six ? sizeof r->a.six : sizeof r->a.four, .ai_addr = (struct sockaddr *)&r->a, .ai_next = *out};
    if (is_six) r->a.six = (struct sockaddr_in6){.sin6_family = AF_INET6, .sin6_port = htons(port), .sin6_addr = six}; else r->a.four = (struct sockaddr_in){.sin_family = AF_INET, .sin_port = htons(port), .sin_addr = four};
    *out = &r->info;
  }
  if (!*out) return EAI_SOCKTYPE;
  if (host && h->ai_flags & AI_CANONNAME) { char *name = (char *)(*out)->ai_addr + sizeof(struct sockaddr_in6); (*out)->ai_canonname = strcpy(name, host); }
  return 0;
}
void freeaddrinfo(struct addrinfo *a) { for (struct addrinfo *next; a; a = next) { next = a->ai_next; free(a); } }
int getnameinfo(const struct sockaddr *restrict a, socklen_t n, char *restrict host, socklen_t host_size, char *restrict service, socklen_t service_size, int flags) {
  char text[INET6_ADDRSTRLEN] = "";
  int port, mine;
  if (a->sa_family == AF_INET && n >= sizeof(struct sockaddr_in)) { const struct sockaddr_in *i = (const void *)a; inet_ntop(AF_INET, &i->sin_addr, text, sizeof text); port = ntohs(i->sin_port); mine = ntohl(i->sin_addr.s_addr) >> 24 == 127; }
  else if (a->sa_family == AF_INET6 && n >= sizeof(struct sockaddr_in6)) { const struct sockaddr_in6 *i = (const void *)a; inet_ntop(AF_INET6, &i->sin6_addr, text, sizeof text); port = ntohs(i->sin6_port); mine = IN6_IS_ADDR_LOOPBACK(&i->sin6_addr); }
  else return EAI_FAMILY;
  if (!mine && flags & NI_NAMEREQD) return EAI_FAIL;
  if (host && host_size && snprintf(host, host_size, "%s", mine && !(flags & NI_NUMERICHOST) ? "localhost" : text) >= (int)host_size) return EAI_OVERFLOW;
  if (service && service_size) {
    const char *name = NULL;
    if (!(flags & NI_NUMERICSERV)) EACH(i, SERVICES) if (SERVICES[i].port == port) name = SERVICES[i].name;
    if ((name ? snprintf(service, service_size, "%s", name) : snprintf(service, service_size, "%d", port)) >= (int)service_size) return EAI_OVERFLOW;
  }
  return 0;
}
static char *no_aliases[] = {NULL};
struct hostent *gethostbyname2(const char *name, int family) {
  static struct in6_addr address;
  static char *list[2], known[256];
  static struct hostent h;
  struct addrinfo hints = {.ai_family = family, .ai_socktype = SOCK_STREAM}, *a;
  int e = getaddrinfo(name, NULL, &hints, &a);
  if (e) { h_errno = e == EAI_FAIL ? NO_RECOVERY : HOST_NOT_FOUND; return NULL; }
  size_t size = family == AF_INET6 ? 16 : 4;
  memcpy(&address, family == AF_INET6 ? (void *)&((struct sockaddr_in6 *)a->ai_addr)->sin6_addr : (void *)&((struct sockaddr_in *)a->ai_addr)->sin_addr, size);
  freeaddrinfo(a);
  snprintf(known, sizeof known, "%s", name);
  list[0] = (char *)&address;
  h = (struct hostent){known, no_aliases, family, size, list};
  return &h;
}
struct hostent *gethostbyname(const char *name) { return gethostbyname2(name, AF_INET); }
struct hostent *gethostbyaddr(const void *a, socklen_t n, int family) {
  if (family == AF_INET && n == 4 && *(const uint8_t *)a == 127) return gethostbyname("localhost");
  if (family == AF_INET6 && n == 16 && IN6_IS_ADDR_LOOPBACK((const struct in6_addr *)a)) return gethostbyname2("localhost", AF_INET6);
  h_errno = NO_RECOVERY;
  return NULL;
}
static struct servent *service(size_t i, const char *protocol) {
  static struct servent s;
  s = (struct servent){(char *)SERVICES[i].name, no_aliases, htons(SERVICES[i].port), strcmp(protocol ? protocol : "", "udp") ? "tcp" : "udp"};
  return &s;
}
struct servent *getservbyname(const char *name, const char *protocol) { EACH(i, SERVICES) if (!strcmp(SERVICES[i].name, name)) return service(i, protocol); return NULL; }
struct servent *getservbyport(int port, const char *protocol) { EACH(i, SERVICES) if (SERVICES[i].port == ntohs(port)) return service(i, protocol); return NULL; }
static struct protoent *protocol(size_t i) { static struct protoent p; p = (struct protoent){(char *)PROTOCOLS[i].name, no_aliases, PROTOCOLS[i].number}; return &p; }
struct protoent *getprotobyname(const char *name) { EACH(i, PROTOCOLS) if (!strcmp(PROTOCOLS[i].name, name)) return protocol(i); return NULL; }
struct protoent *getprotobynumber(int n) { EACH(i, PROTOCOLS) if (PROTOCOLS[i].number == n) return protocol(i); return NULL; }
