// Who sends: SO_PEERCRED, SO_PASSCRED and SCM_CREDENTIALS. Prints the same on Linux.
#define _GNU_SOURCE
#include <errno.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>
#define P(x) do { errno = 0; long r_ = (x); printf("%s = %ld %d\n", #x, r_, r_ < 0 ? errno : 0); } while (0)

static pid_t me, child;
static const char *who(pid_t p) { return p == me ? "me" : p == child ? "child" : p == 0 ? "nobody" : "?"; }
static long give(int fd, const char *text, struct ucred *as, int pass) {
    union { struct cmsghdr h; char b[128]; } u; memset(&u, 0, sizeof u);
    struct iovec v = { (char *)text, strlen(text) }; struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1, .msg_control = u.b, .msg_controllen = 0 };
    struct cmsghdr *c = &u.h; size_t n = 0;
    if (as) { c->cmsg_level = SOL_SOCKET; c->cmsg_type = SCM_CREDENTIALS; c->cmsg_len = CMSG_LEN(sizeof *as); memcpy(CMSG_DATA(c), as, sizeof *as); n += CMSG_SPACE(sizeof *as); c = (void *)(u.b + n); }
    if (pass >= 0) { c->cmsg_level = SOL_SOCKET; c->cmsg_type = SCM_RIGHTS; c->cmsg_len = CMSG_LEN(sizeof pass); memcpy(CMSG_DATA(c), &pass, sizeof pass); n += CMSG_SPACE(sizeof pass); }
    m.msg_controllen = n; if (!n) m.msg_control = 0; return sendmsg(fd, &m, MSG_NOSIGNAL);
}
static void take(int fd, size_t len, size_t room) {
    char b[64] = ""; union { struct cmsghdr h; char b[128]; } u; struct iovec v = { b, len }; struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1, .msg_control = u.b, .msg_controllen = room };
    errno = 0; long n = recvmsg(fd, &m, MSG_DONTWAIT); printf("  %ld %d \"%.*s\"%s", n, n < 0 ? errno : 0, n > 0 ? (int)n : 0, b, n >= 0 && m.msg_flags & MSG_CTRUNC ? " cut" : "");
    if (n >= 0) for (struct cmsghdr *c = CMSG_FIRSTHDR(&m); c; c = CMSG_NXTHDR(&m, c)) {
        if (c->cmsg_type == SCM_CREDENTIALS) { struct ucred a = { 0 }; memcpy(&a, CMSG_DATA(c), sizeof a); printf(" %s %d %d %d", who(a.pid), a.pid ? a.uid == getuid() : (int)a.uid, a.pid ? a.gid == getgid() : (int)a.gid, (int)c->cmsg_len == (int)CMSG_LEN(sizeof a)); }
        if (c->cmsg_type == SCM_RIGHTS) { int f; memcpy(&f, CMSG_DATA(c), sizeof f); printf(" descriptor %d", close(f)); }
    }
    printf("\n");
}
static void peer(int fd) { struct ucred a = { 0 }; socklen_t n = sizeof a; int r = getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &a, &n); printf("peer %d %d %s %d\n", r, (int)n, who(a.pid), (int)a.uid == (int)getuid()); }

int main(int argc, char **argv) {
    if (argc > 1) {  // The child: connects, says something, and waits for the end.
        struct sockaddr_un a = { AF_UNIX, "sock" }; int c = socket(AF_UNIX, SOCK_STREAM, 0), d = socket(AF_UNIX, SOCK_DGRAM, 0); char b;
        if (connect(c, (void *)&a, sizeof a)) return 1;
        strcpy(a.sun_path, "gram"); if (write(c, "hello", 5) != 5 || sendto(d, "gram", 4, 0, (void *)&a, sizeof a) != 4) return 2;
        if (write(c, "!", 1) != 1) return 3;
        return read(c, &b, 1) != 0;
    }
    me = getpid(); setvbuf(stdout, 0, _IONBF, 0); int on = 1, types[] = { SOCK_STREAM, SOCK_DGRAM, SOCK_SEQPACKET };
    for (int i = 0; i < 3; i++) {
        int s[2]; P(socketpair(AF_UNIX, types[i], 0, s)); peer(s[0]);
        P(give(s[0], "none", 0, -1)); take(s[1], 9, 128);
        P(give(s[0], "before", 0, -1)); P(setsockopt(s[1], SOL_SOCKET, SO_PASSCRED, &on, sizeof on));
        int v = 0; socklen_t l = sizeof v; P(getsockopt(s[1], SOL_SOCKET, SO_PASSCRED, &v, &l)); printf("%d\n", v); take(s[1], 9, 128);
        P(give(s[0], "after", 0, -1)); P(write(s[0], "more", 4)); take(s[1], 64, 128); take(s[1], 64, 128);
        struct ucred own = { me, getuid(), getgid() }, root = { me, 0, 0 }, other = { 1, getuid(), getgid() };
        P(give(s[0], "own", &own, -1)); take(s[1], 64, 128); if (getuid()) { P(give(s[0], "root", &root, -1)); P(give(s[0], "other", &other, -1)); }
        P(give(s[0], "both", &own, 1)); take(s[1], 64, 128); P(give(s[0], "small", &own, 1)); take(s[1], 64, CMSG_SPACE(sizeof own)); P(give(s[0], "none", &own, -1)); take(s[1], 64, 0);
        close(s[0]); close(s[1]);
    }
    struct sockaddr_un a = { AF_UNIX, "sock" }; unlink("sock"); unlink("gram"); int l = socket(AF_UNIX, SOCK_STREAM, 0), g = socket(AF_UNIX, SOCK_DGRAM, 0); peer(l);
    P(bind(l, (void *)&a, sizeof a)); P(listen(l, 4)); strcpy(a.sun_path, "gram"); P(bind(g, (void *)&a, sizeof a)); P(setsockopt(g, SOL_SOCKET, SO_PASSCRED, &on, sizeof on)); P(setsockopt(l, SOL_SOCKET, SO_PASSCRED, &on, sizeof on));
    extern char **environ; char *args[] = { argv[0], "child", 0 }; if (posix_spawn(&child, argv[0], 0, 0, args, environ)) return 1;
    int c = accept(l, 0, 0); peer(c); usleep(300000); int v = 0; socklen_t n = sizeof v; P(getsockopt(c, SOL_SOCKET, SO_PASSCRED, &v, &n)); printf("%d\n", v); take(c, 64, 128); take(g, 64, 128);
    P(close(c)); int st; P(waitpid(child, &st, 0) == child); printf("%d\n", st);
}
