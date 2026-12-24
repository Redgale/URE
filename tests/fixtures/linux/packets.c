/* Sockets that keep messages apart, names that the system chooses, and what stays open while others move or remove it. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <spawn.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <sys/sendfile.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>
#define P(x) do { errno = 0; long r = (x); printf("%s = %ld %d\n", #x, r, r < 0 ? errno : 0); } while (0)

static struct sockaddr_un un(const char *path) { struct sockaddr_un a = { .sun_family = AF_UNIX }; strcpy(a.sun_path, path); return a; }
static int type(int fd) { int t = 0; socklen_t n = sizeof t; getsockopt(fd, SOL_SOCKET, SO_TYPE, &t, &n); return t; }
static void packets(int a, int b) {
    char buf[64] = "";
    P(send(a, "one", 3, 0)); P(send(a, "twotwo", 6, 0)); P(send(a, "", 0, 0)); P(write(a, "four", 4));
    P(recv(b, buf, 64, MSG_PEEK)); P(recv(b, buf, 64, 0)); P(recv(b, buf, 2, 0)); printf("%.2s\n", buf);
    P(recv(b, buf, 64, 0)); P(read(b, buf, 64)); printf("%.4s\n", buf);
    P(recv(b, buf, 64, MSG_DONTWAIT));
    P(send(a, "longer", 6, 0)); P(recv(b, buf, 2, MSG_TRUNC));
    struct iovec v[2] = { { buf, 2 }, { buf + 2, 2 } }; struct msghdr m = { .msg_iov = v, .msg_iovlen = 2 };
    P(sendmsg(a, &m, 0)); P(send(a, "123456", 6, 0));
    P(recvmsg(b, &m, 0)); printf("%x\n", m.msg_flags & (MSG_TRUNC | MSG_EOR)); P(recvmsg(b, &m, 0)); printf("%x %.4s\n", m.msg_flags & MSG_TRUNC, buf);
    // A descriptor on the way.
    union { char c[CMSG_SPACE(sizeof(int))]; struct cmsghdr h; } u; memset(&u, 0, sizeof u); int p[2], got = -1; P(pipe(p));
    m.msg_control = &u; m.msg_controllen = sizeof u; u.h.cmsg_level = SOL_SOCKET; u.h.cmsg_type = SCM_RIGHTS; u.h.cmsg_len = CMSG_LEN(sizeof(int)); memcpy(CMSG_DATA(&u.h), &p[1], sizeof(int));
    P(send(a, "before", 6, 0)); P(sendmsg(a, &m, 0)); P(recv(b, buf, 64, 0));
    memset(&u, 0, sizeof u); m.msg_controllen = sizeof u; P(recvmsg(b, &m, 0)); memcpy(&got, CMSG_DATA(&u.h), sizeof(int)); P(write(got, "x", 1)); P(read(p[0], buf, 9)); close(got); close(p[0]); close(p[1]);
    char *big = calloc(1, 100000); P(send(a, big, 100000, 0)); int n = 0; for (int all = 0; all < 100000; all += n) { n = recv(b, big, 100000, 0); if (n <= 0) break; } printf("%d\n", n); free(big);
    // As many as fit.
    fcntl(a, F_SETFL, O_NONBLOCK); char k[1000] = ""; int sent = 0; while (send(a, k, 1000, 0) == 1000) sent++; printf("%d %d\n", sent > 10, errno);
    struct pollfd f = { a, POLLOUT, 0 }; P(poll(&f, 1, 0)); int came = 0; while (recv(b, k, 1000, MSG_DONTWAIT) == 1000) came++; printf("%d\n", came == sent); P(poll(&f, 1, 0));
    send(a, "last", 4, 0); P(shutdown(a, SHUT_WR)); P(recv(b, buf, 64, 0)); P(recv(b, buf, 64, 0)); P(send(b, "back", 4, 0)); P(recv(a, buf, 64, 0)); close(b); P(recv(a, buf, 64, 0)); P(send(a, "x", 1, MSG_NOSIGNAL)); close(a);
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0);
    int s[2]; P(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, s)); printf("%d\n", type(s[0]) == SOCK_SEQPACKET); packets(s[0], s[1]);
    struct sockaddr_un a = un("sock"), b; socklen_t n = sizeof b;
    int l = socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0); P(bind(l, (void *)&a, sizeof a)); P(listen(l, 5));
    int c = socket(AF_UNIX, SOCK_SEQPACKET, 0); P(send(c, "x", 1, 0)); P(connect(c, (void *)&a, sizeof a)); int d = accept(l, 0, 0); printf("%d %d\n", d >= 0, type(d) == SOCK_SEQPACKET); packets(d, c);
    int w = socket(AF_UNIX, SOCK_STREAM, 0); P(connect(w, (void *)&a, sizeof a)); close(w);
    // The name is free when its file is gone, though the first still listens.
    int l2 = socket(AF_UNIX, SOCK_SEQPACKET, 0); P(bind(l2, (void *)&a, sizeof a)); P(unlink("sock")); P(bind(l2, (void *)&a, sizeof a)); P(listen(l2, 5));
    c = socket(AF_UNIX, SOCK_SEQPACKET, 0); P(connect(c, (void *)&a, sizeof a)); P(accept4(l2, 0, 0, SOCK_NONBLOCK) >= 0); fcntl(l, F_SETFL, O_NONBLOCK); P(accept(l, 0, 0)); close(c);
    P(rename("sock", "moved")); a = un("moved"); c = socket(AF_UNIX, SOCK_SEQPACKET, 0); P(connect(c, (void *)&a, sizeof a)); close(c); close(l); close(l2); unlink("moved");
    // Names that the system chooses: five digits.
    for (int t = SOCK_STREAM; t <= SOCK_DGRAM; t++) {
        int x = socket(AF_UNIX, t, 0); sa_family_t any = AF_UNIX; P(bind(x, (void *)&any, sizeof any)); n = sizeof b; P(getsockname(x, (void *)&b, &n)); printf("%d %d %zu\n", n, b.sun_path[0], strspn(b.sun_path + 1, "0123456789abcdef"));
        if (t == SOCK_DGRAM) { int y = socket(AF_UNIX, t, 0); P(sendto(y, "hi", 2, 0, (void *)&b, n)); char k[4]; P(recv(x, k, 4, 0)); close(y); }
        close(x);
    }
    // A file onto itself.
    int f = open("file", O_RDWR | O_CREAT, 0644), g = open("file", O_RDONLY); P(write(f, "0123456789", 10)); off_t from = 0, to = 5;
    P(copy_file_range(f, &from, f, &to, 6, 0)); P(copy_file_range(g, &from, f, &to, 6, 0)); P(copy_file_range(g, &from, f, &to, 5, 0)); char k[20] = ""; P(pread(f, k, 19, 0)); puts(k);
    // Folders that move while they are open, or are where somebody works.
    P(mkdir("one", 0755)); P(mkdir("one/in", 0755)); close(creat("one/in/f", 0644)); int o = open("one", O_DIRECTORY), i = open("one/in", O_DIRECTORY);
    P(chdir("one/in")); P(rename("../../one", "../../two")); P(openat(o, "in/f", O_RDONLY) >= 0); P(openat(i, "f", O_RDONLY) >= 0); P(mkdir("../../one", 0755)); P(faccessat(o, "in", F_OK, 0));
    char at[4096]; printf("%s\n", strrchr(getcwd(at, 4096), 'o')); P(access("f", F_OK)); P(chdir("../.."));
    P(rmdir("one")); P(fchdir(o)); char cwd[4096]; printf("%s\n", strrchr(getcwd(cwd, 4096), '/')); P(chdir(".."));
    // Times come back as they were given.
    struct timespec now, t[2]; clock_gettime(CLOCK_REALTIME, &now); t[0] = t[1] = now; P(futimens(f, t)); struct stat st; fstat(f, &st); printf("%d %d\n", st.st_mtim.tv_nsec == now.tv_nsec, st.st_atim.tv_nsec == now.tv_nsec);
    // One of them stays when only the other is given.
    t[0].tv_nsec = UTIME_OMIT; t[1].tv_sec = 1000; t[1].tv_nsec = 5000000; P(futimens(f, t)); fstat(f, &st); printf("%d %ld %ld\n", st.st_atim.tv_sec == now.tv_sec, (long)st.st_mtim.tv_sec, st.st_mtim.tv_nsec); close(f);
    P(close(creat("times", 0644))); struct stat was; stat("times", &was); P(utimensat(AT_FDCWD, "times", t, 0)); stat("times", &st); printf("%d %ld\n", st.st_atim.tv_sec == was.st_atim.tv_sec, (long)st.st_mtim.tv_sec);
    // A connection takes this much before anybody reads.
    int q[2]; P(socketpair(AF_UNIX, SOCK_STREAM, 0, q)); char *much = calloc(1, 150000); P(write(q[0], much, 150000)); int all = 0; while (all < 150000 && (n = read(q[1], much, 150000)) > 0) all += n; printf("%d\n", all);
    P(prctl(PR_GET_KEEPCAPS)); P(prctl(PR_SET_KEEPCAPS, 1)); P(prctl(PR_GET_KEEPCAPS)); P(prctl(PR_SET_KEEPCAPS, 7));
    // From where the kernel copies, and to where.
    int in[2], out[2]; P(pipe(in)); P(pipe(out)); P(write(in[1], "ab", 2)); P(write(q[0], "cd", 2)); f = open("file", O_RDWR); int z = open("/dev/zero", 0), dir = open(".", 0), end = open("file", O_WRONLY | O_APPEND); off_t none = 0;
    P(sendfile(q[0], in[0], 0, 9)); P(sendfile(out[1], in[0], 0, 9)); P(sendfile(q[0], q[1], 0, 9)); P(sendfile(out[1], q[1], 0, 9)); P(sendfile(out[1], f, 0, 9)); P(sendfile(q[0], z, 0, 9)); P(sendfile(out[1], dir, 0, 9)); P(sendfile(q[0], in[0], &none, 9)); P(sendfile(f, in[1], 0, 1)); lseek(f, 0, 0); P(sendfile(end, f, 0, 2));
    P(copy_file_range(f, 0, end, 0, 2, 0)); P(copy_file_range(in[0], 0, f, 0, 2, 0)); P(copy_file_range(dir, 0, f, 0, 2, 0)); P(copy_file_range(f, 0, out[1], 0, 2, 0));
    // Limits of another process, and what faccessat2 does not know.
    int hold[2]; P(pipe(hold)); pid_t child; char *cat[] = { "cat", 0 }; posix_spawn_file_actions_t acts; posix_spawn_file_actions_init(&acts); posix_spawn_file_actions_adddup2(&acts, hold[0], 0); posix_spawn_file_actions_addclose(&acts, hold[1]);
    printf("%d\n", posix_spawnp(&child, "cat", &acts, 0, cat, environ)); struct rlimit lim; P(prlimit(child, RLIMIT_NOFILE, 0, &lim)); lim.rlim_cur = 77; P(prlimit(child, RLIMIT_NOFILE, &lim, 0)); lim.rlim_cur = 0; P(prlimit(child, RLIMIT_NOFILE, 0, &lim)); printf("%d\n", (int)lim.rlim_cur); P(prlimit(99999999, RLIMIT_NOFILE, 0, &lim));
    P(getrlimit(RLIMIT_NOFILE, &lim)); printf("%d\n", (int)lim.rlim_cur != 77 && lim.rlim_max >= 4096); close(hold[1]); printf("%d\n", waitpid(child, 0, 0) == child);
    P(syscall(SYS_faccessat2, AT_FDCWD, "file", R_OK, 2)); P(syscall(SYS_faccessat2, AT_FDCWD, "file", R_OK, AT_EACCESS));
}
