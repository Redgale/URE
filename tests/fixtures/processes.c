/* Starting and waiting for programs. Must print the same on Linux and in URE. */
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
extern char **environ;

static void ended(const char *what, int s) { if (WIFEXITED(s)) printf("%s: exit %d\n", what, WEXITSTATUS(s)); else printf("%s: signal %d\n", what, WTERMSIG(s)); fflush(stdout); }
static pid_t run(const char *script) { char *argv[] = {"sh", "-c", (char *)script, NULL}; pid_t p = -1; int e = posix_spawnp(&p, "sh", NULL, NULL, argv, environ); if (e) printf("spawn: %s\n", strerror(e)); return p; }

int main(int argc, char **argv) {
  int s, fds[2];
  if (argc > 1) { execvp(argv[1], argv + 1); printf("exec failed: %d\n", errno == ENOENT); return 1; }
  setvbuf(stdout, NULL, _IOLBF, 0);
  ended("system", system("echo from system; exit 3")); printf("shell %d\n", system(NULL) != 0); ended("missing", system("no_such_program_ 2>/dev/null"));

  char line[100];
  FILE *f = popen("echo one; echo two; exit 5", "r");
  while (fgets(line, sizeof line, f)) printf("popen read %s", line);
  ended("pclose", pclose(f));
  f = popen("tr a-z A-Z", "w"); fprintf(f, "written to a program\n"); ended("pclose", pclose(f));

  posix_spawn_file_actions_t a; posix_spawn_file_actions_init(&a); posix_spawn_file_actions_addopen(&a, 1, "out.txt", O_WRONLY | O_CREAT | O_TRUNC, 0644); posix_spawn_file_actions_adddup2(&a, 1, 2);
  char *args[] = {"sh", "-c", "echo to file; echo errors too >&2; echo $VALUE; pwd | wc -l", NULL}, *env[] = {"VALUE=passed", getenv("PATH") - 5, NULL};
  pid_t p; int e = posix_spawnp(&p, "sh", &a, NULL, args, env); posix_spawn_file_actions_destroy(&a); printf("spawned %d\n", e); printf("same %d\n", waitpid(p, &s, 0) == p); ended("actions", s);
  f = fopen("out.txt", "r"); while (fgets(line, sizeof line, f)) printf("file: %s", line); fclose(f);
  /* A program found through PATH, started in another directory. */
  mkdir("elsewhere", 0755); posix_spawn_file_actions_init(&a); posix_spawn_file_actions_addchdir_np(&a, "elsewhere"); char *where[] = {"sh", "-c", "basename $(pwd)", NULL};
  e = posix_spawnp(&p, "sh", &a, NULL, where, environ); posix_spawn_file_actions_destroy(&a); printf("spawned elsewhere %d\n", e); if (!e) waitpid(p, &s, 0); rmdir("elsewhere");

  pid_t slow = run("sleep 0.3; exit 1"), fast = run("exit 2"); printf("running %d\n", waitpid(slow, &s, WNOHANG)); p = wait(&s); printf("fast first %d\n", p == fast); ended("any", s); p = waitpid(-1, &s, 0); printf("then slow %d\n", p == slow); ended("any", s);
  printf("none left %d\n", wait(&s) == -1 && errno == ECHILD); printf("again %d\n", waitpid(slow, &s, 0) == -1 && errno == ECHILD);
  p = run("sleep 10"); printf("alive %d\n", kill(p, 0)); kill(p, SIGTERM); waitpid(p, &s, 0); ended("killed", s); printf("gone %d\n", kill(p, 0) == -1 && errno == ESRCH);

  pipe(fds); int saved = dup(1); dup2(fds[1], 1); close(fds[1]); system("echo through dup2"); dup2(saved, 1); close(saved); ssize_t n = read(fds[0], line, sizeof line); printf("got %.*s", (int)n, line); printf("end %zd\n", read(fds[0], line, 1));
  char *none[] = {"x", NULL}; printf("not found %d\n", posix_spawn(&p, "/nowhere/x", NULL, NULL, none, environ) == ENOENT); mkdir("sub", 0755); chdir("sub"); system("basename $(pwd)"); chdir(".."); printf("pid %d\n", getpid() > 1); umask(022); printf("umask %o chmod %d\n", (unsigned)umask(022), chmod("out.txt", 0600));
  char self[200]; snprintf(self, sizeof self, "%s sh -c 'echo replaced; exit 7'", argv[0]); ended("exec", system(self)); snprintf(self, sizeof self, "%s /nowhere/y", argv[0]); ended("exec", system(self));
}
