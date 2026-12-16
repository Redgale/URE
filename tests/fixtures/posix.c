/* Parts of POSIX that URE adds to wasi-libc. Must print the same on Linux and in URE. */
#include <errno.h>
#include <pwd.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
static volatile int caught;
static void handler(int s) { caught = s; }
/* With the environment as a third argument, as Unix programs may have it. */
int main(int argc, char **argv, char **envp) {
  int path = 0; for (; *envp; envp++) path |= !strncmp(*envp, "PATH=", 5); printf("main %d %d %d\n", argc, argv[1] == NULL, path);
  sigset_t a, old; sigemptyset(&a); sigaddset(&a, SIGTERM); sigaddset(&a, SIGCHLD); sigdelset(&a, SIGCHLD); printf("members %d %d\n", sigismember(&a, SIGTERM), sigismember(&a, SIGCHLD)); sigfillset(&a); printf("full %d\n", sigismember(&a, SIGHUP));
  sigemptyset(&a); sigaddset(&a, SIGUSR2); sigprocmask(SIG_BLOCK, &a, NULL); sigaddset(&a, SIGHUP); sigprocmask(SIG_SETMASK, &a, &old); printf("old %d %d\n", sigismember(&old, SIGUSR2), sigismember(&old, SIGHUP)); sigprocmask(SIG_UNBLOCK, &a, NULL); sigprocmask(SIG_BLOCK, NULL, &old); printf("now %d\n", sigismember(&old, SIGUSR2)); errno = 0; printf("bad %d\n", sigaddset(&a, 1000) == -1 && errno == EINVAL);
  struct sigaction n = {0}, o; n.sa_handler = handler; sigaction(SIGUSR1, &n, NULL); raise(SIGUSR1); printf("caught %d\n", caught == SIGUSR1); sigaction(SIGUSR1, NULL, &o); printf("handler %d\n", o.sa_handler == handler); kill(getpid(), SIGUSR1); printf("kill %d\n", caught == SIGUSR1);
  char name[] = "./tXXXXXX", dir[] = "./dXXXXXX", text[9] = {0}; int fd = mkstemp(name); printf("mkstemp %d %d\n", fd >= 0, strcmp(name, "./tXXXXXX") != 0); write(fd, "temp", 4); lseek(fd, 0, SEEK_SET); read(fd, text, 8); printf("%s %d\n", text, unlink(name)); close(fd);
  printf("shell %d tool %d dir %d none %d text %d\n", access("/bin/sh", X_OK), access("./p", R_OK | X_OK), access(".", X_OK | W_OK), access("./none", F_OK), access("/bin/none", X_OK));
  struct stat s; printf("mkdtemp %d\n", mkdtemp(dir) == dir && stat(dir, &s) == 0 && S_ISDIR(s.st_mode)); rmdir(dir); char wrong[] = "nothing"; errno = 0; printf("wrong %d\n", mkstemp(wrong) == -1 && errno == EINVAL);
  FILE *f = tmpfile(); fputs("kept", f); rewind(f); printf("tmpfile %s\n", fgets(text, 9, f)); fclose(f);
  struct passwd *p = getpwuid(getuid()); printf("user %d %d\n", p && p->pw_uid == getuid(), p && getpwnam(p->pw_name) != NULL); printf("login %d\n", getlogin() != NULL || errno); printf("home %d\n", p && p->pw_dir[0] == '/'); printf("nobody %d\n", getpwnam("no such user") == NULL);
}
