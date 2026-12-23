// Programs that need much memory: system calls with everything they point to above 2 GiB, and with all of 4 GiB taken.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define SAY(x) do { long r_ = (long)(x); printf("%s %s: %ld\n", when, #x, r_ < 0 ? -(long)errno : r_); } while (0)
struct all { char name[64], to[64], text[4096], back[4096]; struct stat s; struct pollfd p[2]; struct iovec v[2]; struct msghdr m; struct timespec t; int fds[2]; char *argv[4], *envp[2]; };

static void calls(const char *when, struct all *a)
{
	memset(a, 0, sizeof *a); strcpy(a->name, "a file with a name"); strcpy(a->to, "another");
	int f; SAY((f = open(a->name, O_CREAT | O_RDWR | O_TRUNC, 0644)) >= 0);
	strcpy(a->text, "what it holds"); SAY(write(f, a->text, strlen(a->text)));
	SAY(pread(f, a->back, sizeof a->back, 0)); SAY(strcmp(a->text, a->back));
	SAY(stat(a->name, &a->s)); SAY(a->s.st_size); SAY(access("not there", F_OK)); SAY(rename(a->name, a->to)); SAY(access(a->to, R_OK));
	SAY(symlink(a->to, a->name)); SAY(readlink(a->name, a->back, sizeof a->back)); SAY(strncmp(a->back, a->to, 7));
	SAY(getcwd(a->back, sizeof a->back) == a->back); SAY(unlink(a->name)); SAY(unlink(a->to)); close(f);
	SAY(socketpair(AF_UNIX, SOCK_STREAM, 0, a->fds));
	a->v[0] = (struct iovec){ a->text, 5 }; a->v[1] = (struct iovec){ a->text + 5, 3 }; a->m.msg_iov = a->v; a->m.msg_iovlen = 2; SAY(sendmsg(a->fds[0], &a->m, 0));
	a->p[0] = (struct pollfd){ a->fds[0], POLLIN, 0 }; a->p[1] = (struct pollfd){ a->fds[1], POLLIN, 0 }; SAY(poll(a->p, 2, 1000)); SAY(a->p[1].revents);
	memset(a->back, 0, 16); SAY(read(a->fds[1], a->back, 16)); SAY(strncmp(a->back, a->text, 8)); close(a->fds[0]); close(a->fds[1]);
	SAY(clock_gettime(CLOCK_REALTIME, &a->t)); SAY(a->t.tv_sec > 1700000000);
	strcpy(a->to, "/bin/echo"); a->argv[0] = a->to; a->argv[1] = a->text; strcpy(a->name, "A=b"); a->envp[0] = a->name; fflush(stdout);
	pid_t p = vfork(); if (!p) { execve(a->to, a->argv, a->envp); _exit(9); }
	int s; SAY(waitpid(p, &s, 0) == p); SAY(s);
}

int main(void)
{
	static struct all own; unsigned long long sum = 0; char *high = 0;
	calls("low", &own);
	for (size_t size = 64 << 20; size >= 1 << 12; size /= 16) for (char *p; sum < 5ull << 30 && (p = malloc(size)); sum += size)
		if (!high && sum > 5ull << 29) { high = p; if (sizeof(void *) == 4 && (size_t)high >> 31 == 0) puts("this is not high"); calls("high", (struct all *)high); }
	printf("%d\n", sum > 4000ull << 20);
	calls("full", (struct all *)high); calls("full, low", &own);
	return 0;
}
