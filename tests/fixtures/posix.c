/* Parts of POSIX that URE adds to wasi-libc. Must print the same on Linux and in URE. */
#include <errno.h>
#include <poll.h>
#include <pwd.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
static volatile int caught;
static void handler(int s) { caught = s; }
/* What may interrupt a handler: other signals, and with SA_NODEFER the same one. */
static int depth, left; static void nests(int n) { printf("%d>%d ", depth, n == SIGUSR1 ? 1 : 2); depth++; if (left-- > 0) { raise(SIGUSR1); raise(SIGUSR2); } printf("<%d ", --depth); }
static void signals(int flags, int masked) { struct sigaction a = {0}; left = 3; a.sa_handler = nests; a.sa_flags = flags; if (masked) sigaddset(&a.sa_mask, SIGUSR2); sigaction(SIGUSR1, &a, NULL); sigaction(SIGUSR2, &a, NULL); raise(SIGUSR1); puts(""); signal(SIGUSR1, SIG_DFL); signal(SIGUSR2, SIG_DFL); }
static int looks(int fd, int events) { struct pollfd p = {fd, events, 0}; int n = poll(&p, 1, 0); return n < 0 ? -1 : p.revents & (POLLIN | POLLOUT | POLLERR | POLLHUP); }
static int selects(int fd, int writes) { fd_set f; FD_ZERO(&f); FD_SET(fd, &f); struct timeval t = {0}; int n = select(fd + 1, writes ? NULL : &f, writes ? &f : NULL, NULL, &t); return n * 10 + FD_ISSET(fd, &f); }
static void ends(void) {
#define SAY(e) printf(#e "%s%s%s%s;", e & POLLIN ? " in" : "", e & POLLOUT ? " out" : "", e & POLLERR ? " error" : "", e & POLLHUP ? " end" : "")
  int p[2]; pipe(p); SAY(looks(p[0], POLLIN)); SAY(looks(p[1], POLLIN)); SAY(looks(p[1], POLLOUT)); write(p[1], "x", 1); SAY(looks(p[0], POLLIN)); close(p[1]); SAY(looks(p[0], POLLIN)); char c; read(p[0], &c, 1); SAY(looks(p[0], POLLIN)); printf("%d\n", selects(p[0], 0)); close(p[0]);
  pipe(p); printf("%d ", selects(p[1], 0)); close(p[0]); SAY(looks(p[1], POLLIN)); SAY(looks(p[1], POLLOUT)); SAY(looks(p[1], POLLIN | POLLOUT)); printf("%d %d\n", selects(p[1], 0), selects(p[1], 1)); close(p[1]);
}
/* With the environment as a third argument, as Unix programs may have it. */
int main(int argc, char **argv, char **envp) {
  char **envp0 = envp; if (argc > 1 && !strcmp(argv[1], "abort")) { signal(SIGABRT, handler); abort(); }
  int path = 0; for (; *envp; envp++) path |= !strncmp(*envp, "PATH=", 5); printf("main %d %d %d\n", argc, argv[1] == NULL, path);
  sigset_t a, old; sigemptyset(&a); sigaddset(&a, SIGTERM); sigaddset(&a, SIGCHLD); sigdelset(&a, SIGCHLD); printf("members %d %d\n", sigismember(&a, SIGTERM), sigismember(&a, SIGCHLD)); sigfillset(&a); printf("full %d\n", sigismember(&a, SIGHUP));
  sigemptyset(&a); sigaddset(&a, SIGUSR2); sigprocmask(SIG_BLOCK, &a, NULL); sigaddset(&a, SIGHUP); sigprocmask(SIG_SETMASK, &a, &old); printf("old %d %d\n", sigismember(&old, SIGUSR2), sigismember(&old, SIGHUP)); sigprocmask(SIG_UNBLOCK, &a, NULL); sigprocmask(SIG_BLOCK, NULL, &old); printf("now %d\n", sigismember(&old, SIGUSR2)); errno = 0; printf("bad %d\n", sigaddset(&a, 1000) == -1 && errno == EINVAL);
  struct sigaction n = {0}, o; n.sa_handler = handler; sigaction(SIGUSR1, &n, NULL); raise(SIGUSR1); printf("caught %d\n", caught == SIGUSR1); sigaction(SIGUSR1, NULL, &o); printf("handler %d\n", o.sa_handler == handler); kill(getpid(), SIGUSR1); printf("kill %d\n", caught == SIGUSR1);
  char name[] = "./tXXXXXX", dir[] = "./dXXXXXX", text[9] = {0}; int fd = mkstemp(name); printf("mkstemp %d %d\n", fd >= 0, strcmp(name, "./tXXXXXX") != 0); write(fd, "temp", 4); lseek(fd, 0, SEEK_SET); read(fd, text, 8); printf("%s %d\n", text, unlink(name)); close(fd);
  printf("shell %d tool %d dir %d none %d text %d\n", access("/bin/sh", X_OK), access("./p", R_OK | X_OK), access(".", X_OK | W_OK), access("./none", F_OK), access("/bin/none", X_OK));
  struct stat s; printf("mkdtemp %d\n", mkdtemp(dir) == dir && stat(dir, &s) == 0 && S_ISDIR(s.st_mode)); rmdir(dir); char wrong[] = "nothing"; errno = 0; printf("wrong %d\n", mkstemp(wrong) == -1 && errno == EINVAL);
  FILE *f = tmpfile(); fputs("kept", f); rewind(f); printf("tmpfile %s\n", fgets(text, 9, f)); fclose(f);
  int k = socket(AF_INET, SOCK_STREAM, 0), on = 0; socklen_t size = sizeof on; getsockopt(k, SOL_SOCKET, SO_REUSEADDR, &on, &size); printf("option %d", on); on = 1; setsockopt(k, SOL_SOCKET, SO_REUSEADDR, &on, size); on = 0; getsockopt(k, SOL_SOCKET, SO_REUSEADDR, &on, &size); printf(" %d", on); close(k); k = socket(AF_INET, SOCK_STREAM, 0); getsockopt(k, SOL_SOCKET, SO_REUSEADDR, &on, &size); printf(" %d\n", on); close(k);
  char self[] = "./p", *again[] = {self, "abort", NULL}; pid_t pid; int state; fflush(stdout); posix_spawn(&pid, self, NULL, NULL, again, envp0); waitpid(pid, &state, 0); printf("aborted %d %d\n", WIFSIGNALED(state), WIFSIGNALED(state) && WTERMSIG(state) == SIGABRT);
  signals(0, 0); signals(SA_NODEFER, 0); signals(0, 1); ends();
  struct passwd *p = getpwuid(getuid()); printf("user %d %d\n", p && p->pw_uid == getuid(), p && getpwnam(p->pw_name) != NULL); printf("login %d\n", getlogin() != NULL || errno); printf("home %d\n", p && p->pw_dir[0] == '/'); printf("nobody %d\n", getpwnam("no such user") == NULL);
}
