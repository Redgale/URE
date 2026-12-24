// splice(): between pipes, sockets and files, as programs copy without looking at the data (Go's io.Copy, among others).
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>
#define IS(x) do { if (!(x)) printf("line %d: not %s (%s)\n", __LINE__, #x, strerror(errno)); } while (0)
#define FAILS(x, e) do { errno = 0; long r_ = (x); if (r_ != -1 || errno != e) printf("line %d: %s gave %ld (%s)\n", __LINE__, #x, r_, strerror(errno)); } while (0)

int main(void) {
  setvbuf(stdout, NULL, _IONBF, 0); signal(SIGPIPE, SIG_IGN);
  int p[2], q[2], s[2], f; char b[64] = "";
  IS(!pipe(p) && !pipe(q) && !socketpair(AF_UNIX, SOCK_STREAM, 0, s));
  // A socket into a pipe, from there into another, and back into the socket.
  IS(write(s[0], "hello splice", 12) == 12); printf("%zd ", splice(s[1], 0, p[1], 0, 1 << 20, 0)); printf("%zd ", splice(p[0], 0, q[1], 0, 5, 0)); printf("%zd ", splice(p[0], 0, s[1], 0, 1 << 20, SPLICE_F_MOVE | SPLICE_F_MORE));
  IS(read(q[0], b, 60) == 5); printf("%s ", b); memset(b, 0, 64); IS(read(s[0], b, 60) == 7); printf("%s\n", b);
  // Files, with and without places of their own.
  f = open("file", O_RDWR | O_CREAT | O_TRUNC, 0644); IS(write(f, "0123456789", 10) == 10 && lseek(f, 1, SEEK_SET) == 1);
  off_t at = 7; printf("%zd ", splice(f, &at, p[1], 0, 100, 0)); printf("%lld %lld ", (long long) at, (long long) lseek(f, 0, SEEK_CUR)); printf("%zd ", splice(f, 0, p[1], 0, 2, 0)); printf("%lld ", (long long) lseek(f, 0, SEEK_CUR));
  at = 20; printf("%zd ", splice(f, &at, p[1], 0, 9, 0)); at = 4; printf("%zd ", splice(p[0], 0, f, &at, 3, 0)); printf("%lld ", (long long) at); IS(lseek(f, 0, SEEK_SET) == 0); memset(b, 0, 64); IS(read(f, b, 60) == 10); printf("%s ", b);
  printf("%zd ", splice(p[0], 0, f, 0, 9, 0)); printf("%lld\n", (long long) lseek(f, 0, SEEK_END));
  // What cannot be.
  FAILS(splice(f, 0, s[1], 0, 1, 0), EINVAL); FAILS(splice(p[0], &at, q[1], 0, 1, 0), ESPIPE); FAILS(splice(p[1], 0, q[1], 0, 1, 0), EBADF); FAILS(splice(77, 0, q[1], 0, 1, 0), EBADF); FAILS(splice(p[0], 0, p[1], 0, 1, 0), EINVAL); IS(splice(p[0], 0, q[1], 0, 0, 0) == 0);
  FAILS(splice(p[0], 0, q[1], 0, 1, SPLICE_F_NONBLOCK), EAGAIN); IS(!fcntl(s[1], F_SETFL, O_NONBLOCK)); FAILS(splice(s[1], 0, p[1], 0, 1, 0), EAGAIN); IS(!fcntl(s[1], F_SETFL, 0));
  // More than a pipe has room for: nothing is lost, and nobody waits for more room than there is.
  enum { SIZE = 300000 }; char *all = malloc(SIZE), *got = malloc(SIZE); for (int i = 0; i < SIZE; i++) all[i] = i * 7 + i / 251;
  int in = open("large", O_RDWR | O_CREAT | O_TRUNC, 0644), out = open("copy", O_RDWR | O_CREAT | O_TRUNC, 0644); IS(write(in, all, SIZE) == SIZE && !lseek(in, 0, SEEK_SET));
  long sum = 0; ssize_t n; while ((n = splice(in, 0, p[1], 0, SIZE, 0)) > 0) while (n > 0) { ssize_t m = splice(p[0], 0, out, 0, n, 0); if (m <= 0) { printf("stopped: %zd\n", m); return 1; } n -= m; sum += m; }
  IS(pread(out, got, SIZE, 0) == SIZE); printf("%ld %s ", sum, memcmp(all, got, SIZE) ? "changed" : "the same");
  // Into a full pipe.
  IS(!fcntl(q[1], F_SETFL, O_NONBLOCK)); while (write(q[1], all, 4096) > 0) {} IS(write(p[1], "kept", 4) == 4); FAILS(splice(p[0], 0, q[1], 0, 4, SPLICE_F_NONBLOCK), EAGAIN); memset(b, 0, 64); IS(read(p[0], b, 9) == 4); printf("%s\n", b);
  // It waits for data, and hears of the end.
  pid_t child = vfork(); if (!child) { dup2(p[1], 1); execlp("sh", "sh", "-c", "sleep 0.1; printf late", (char *) 0); _exit(1); }
  close(p[1]); IS(!pipe(q)); printf("%zd ", splice(p[0], 0, q[1], 0, 100, 0)); IS(waitpid(child, 0, 0) == child); printf("%zd ", splice(p[0], 0, q[1], 0, 100, 0));
  close(s[0]); printf("%zd ", splice(s[1], 0, q[1], 0, 100, 0)); IS(!pipe(p)); close(q[0]); IS(write(p[1], "x", 1) == 1); FAILS(splice(p[0], 0, q[1], 0, 1, 0), EPIPE); printf("done\n");
}
