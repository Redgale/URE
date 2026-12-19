/* Starting programs and waiting for them, on top of URE's system calls. Linked as libure.a. */
#include "ure.h"
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;
static const char SHELL[] = "/bin/sh";

pid_t getpid(void) { return ure_getpid(); }
pid_t getppid(void) { return ure_getppid(); }
pid_t getpgid(pid_t p) { return result(ure_group(p, UNCHANGED)); }
pid_t getpgrp(void) { return getpgid(0); }
int setpgid(pid_t p, pid_t group) { if (p < 0 || group < 0) { errno = EINVAL; return -1; } return result(ure_group(p, group)) < 0 ? -1 : 0; }
/* A session is everything started from one terminal window, and there is no leaving it. */
pid_t setsid(void) { errno = EPERM; return -1; }
pid_t getsid(pid_t p) { return getpgid(p); }

/* The kernel copies this process where the runtime stops it, which writes down the calls it is in. The unused part of the stack
   has room for that. */
__attribute__((noinline)) pid_t fork(void) { extern unsigned char __stack_low; uintptr_t low = ((uintptr_t)&__stack_low + 31) & ~(uintptr_t)15; return result(ure_fork(low)); }
pid_t vfork(void) { return fork(); }

pid_t wait4(pid_t pid, int *status, int options, struct rusage *used) {
  int s = 0, r = result(ure_wait_for(pid, options, &s));
  if (r > 0 && status) *status = s;
  /* Browsers do not tell how long a worker computed. */
  if (used) memset(used, 0, sizeof *used);
  return r;
}
pid_t wait3(int *status, int options, struct rusage *used) { return wait4(-1, status, options, used); }
pid_t waitpid(pid_t pid, int *status, int options) { return wait4(pid, status, options, NULL); }
pid_t wait(int *status) { return waitpid(-1, status, 0); }
/* Exits are reported whether WEXITED was given or not. */
int waitid(idtype_t type, id_t id, siginfo_t *info, int options) {
  if ((type != P_ALL && type != P_PID && type != P_PGID) || !(options & (WEXITED | WSTOPPED | WCONTINUED)) || options & ~(WEXITED | WSTOPPED | WCONTINUED | WNOHANG | WNOWAIT) || (type != P_ALL && (int)id <= 0 && !(type == P_PGID && !id))) { errno = EINVAL; return -1; }
  int s = 0, r = result(ure_wait_for(type == P_ALL ? -1 : type == P_PID ? (pid_t)id : -(pid_t)id, options & ~WEXITED, &s));
  if (r < 0) return -1;
  memset(info, 0, sizeof *info);
  if (!r) return 0;
  info->si_signo = SIGCHLD; info->si_pid = r;
  if (s == 0xffff) { info->si_code = CLD_CONTINUED; info->si_status = SIGCONT; }
  else if ((s & 0xff) == 0x7f) { info->si_code = CLD_STOPPED; info->si_status = s >> 8 & 0xff; }
  else if (s & 0x7f) { info->si_code = CLD_KILLED; info->si_status = s & 0x7f; }
  else { info->si_code = CLD_EXITED; info->si_status = s >> 8 & 0xff; }
  return 0;
}

/* Priorities change nothing here, as the browser decides when workers run. A process can make itself kinder but not less kind,
   as on Linux without privileges, and it knows only its own. */
static int kindness;
static int priority_of(int which, id_t who) {
  if (which != PRIO_PROCESS && which != PRIO_PGRP && which != PRIO_USER) { errno = EINVAL; return 0; }
  if (who && who != (id_t)(which == PRIO_PROCESS ? getpid() : which == PRIO_PGRP ? getpgrp() : getuid())) { errno = ESRCH; return 0; }
  return 1;
}
int getpriority(int which, id_t who) { return priority_of(which, who) ? kindness : -1; }
int setpriority(int which, id_t who, int value) {
  if (!priority_of(which, who)) return -1;
  value = value < -20 ? -20 : value > 19 ? 19 : value;
  if (value < kindness) { errno = EACCES; return -1; }
  kindness = value;
  return 0;
}

/* ---- Starting ---- */
static char *pack(char *const list[], size_t *length) {
  size_t n = 0;
  for (char *const *p = list; *p; p++) n += strlen(*p) + 1;
  char *out = malloc(n + 1), *to = out;
  if (!out) return NULL;
  for (char *const *p = list; *p; p++) to = stpcpy(to, *p) + 1;
  *length = n;
  return out;
}
/* An empty first argument or one that differs from the file cannot be passed on: programs always see their file's name. */
static int start(pid_t *pid, const char *file, char *const argv[], char *const env[], int closed_from, int (*fds)[2], int n_fds, const char *dir) {
  size_t n = 0, argv_length, env_length;
  while (argv[n]) n++;
  char **args = malloc((n + 2) * sizeof *args), *cwd = dir ? realpath(dir, NULL) : getcwd(NULL, 0), *full = NULL, *a = NULL, *e = NULL;
  int r = dir && !cwd ? -errno : -ENOMEM;
  /* A relative path is from the new directory; a bare name is found through PATH. */
  if (dir && cwd && *file != '/' && strchr(file, '/') && (full = malloc(strlen(cwd) + strlen(file) + 2))) stpcpy(stpcpy(stpcpy(full, cwd), "/"), file);
  if (args && cwd) {
    args[0] = full ? full : (char *)file; args[1] = NULL;
    for (size_t i = 1; i < n; i++) { args[i] = argv[i]; args[i + 1] = NULL; }
    a = pack(args, &argv_length); e = pack(env ? env : environ, &env_length);
    if (a && e) r = ure_spawn_with(a, argv_length, e, env_length, cwd, strlen(cwd), closed_from, fds, n_fds);
  }
  free(args); free(cwd); free(full); free(a); free(e);
  if (r < 0) return -r;
  if (pid) *pid = r;
  return 0;
}
/* What each descriptor of the new program will be: one of ours, or closed. Others stay what they are. */
struct places { int n, size, (*at)[2]; };
static int place(struct places *p, int fd, int from) {
  for (int i = 0; i < p->n; i++) if (p->at[i][0] == fd) { p->at[i][1] = from; return 0; }
  if (p->n == p->size) { void *more = realloc(p->at, (p->size = p->size * 2 + 8) * sizeof *p->at); if (!more) return ENOMEM; p->at = more; }
  p->at[p->n][0] = fd; p->at[p->n++][1] = from;
  return 0;
}
static int spawn(pid_t *pid, const char *file, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *attr, char *const argv[], char *const env[]) {
  struct places p = {0};
  int opened = 0, error = 0, closed_from = -1;
  const char *dir = NULL;
  size_t count = 0;
  for (struct ure_spawn_action *a = actions ? actions->first : NULL; a; a = a->next) count += a->kind == URE_SPAWN_OPEN;
  int files[count + 1];
  for (struct ure_spawn_action *a = actions ? actions->first : NULL; a && !error; a = a->next) {
    if (a->kind == URE_SPAWN_CHDIR) dir = a->path;
    else if (a->kind == URE_SPAWN_CLOSE) error = place(&p, a->to, -1);
    else if (a->kind == URE_SPAWN_CLOSE_FROM) {
      closed_from = closed_from < 0 || a->to < closed_from ? a->to : closed_from;
      for (int i = 0; i < p.n; i++) if (p.at[i][0] >= a->to) p.at[i][1] = -1;
    } else if (a->kind == URE_SPAWN_DUP) {
      int from = closed_from >= 0 && a->from >= closed_from ? -1 : a->from;
      for (int i = 0; i < p.n; i++) if (p.at[i][0] == a->from) from = p.at[i][1];
      error = from < 0 ? EBADF : place(&p, a->to, from);
    } else {
      int fd = open(a->path, a->flags, a->mode);
      if (fd < 0) error = errno; else { files[opened++] = fd; fcntl(fd, F_SETFD, FD_CLOEXEC); error = place(&p, a->to, fd); }
    }
  }
  pid_t child;
  if (!error) error = start(&child, file, argv, env, closed_from, p.at, p.n, dir);
  if (!error && attr && attr->flags & POSIX_SPAWN_SETPGROUP) setpgid(child, attr->group);
  if (!error && pid) *pid = child;
  while (opened) close(files[--opened]);
  free(p.at);
  return error;
}
int posix_spawnp(pid_t *restrict pid, const char *restrict file, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *restrict attr, char *const argv[restrict], char *const env[restrict]) { return spawn(pid, file, actions, attr, argv, env); }
int posix_spawn(pid_t *restrict pid, const char *restrict path, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *restrict attr, char *const argv[restrict], char *const env[restrict]) {
  if (strchr(path, '/')) return spawn(pid, path, actions, attr, argv, env);
  char *here = malloc(strlen(path) + 3);
  if (!here) return ENOMEM;
  stpcpy(stpcpy(here, "./"), path);
  int r = spawn(pid, here, actions, attr, argv, env);
  free(here);
  return r;
}
int posix_spawn_file_actions_init(posix_spawn_file_actions_t *a) { a->first = a->last = NULL; return 0; }
int posix_spawn_file_actions_destroy(posix_spawn_file_actions_t *a) {
  for (struct ure_spawn_action *x = a->first, *next; x; x = next) { next = x->next; free(x); }
  return posix_spawn_file_actions_init(a);
}
static int action(posix_spawn_file_actions_t *a, struct ure_spawn_action x, const char *path) {
  struct ure_spawn_action *n = malloc(sizeof *n + strlen(path) + 1);
  if (!n) return ENOMEM;
  *n = x; strcpy(n->path, path); n->next = NULL;
  if (a->last) a->last->next = n; else a->first = n;
  a->last = n;
  return 0;
}
int posix_spawn_file_actions_adddup2(posix_spawn_file_actions_t *a, int from, int to) { return action(a, (struct ure_spawn_action){.kind = URE_SPAWN_DUP, .from = from, .to = to}, ""); }
int posix_spawn_file_actions_addclose(posix_spawn_file_actions_t *a, int fd) { return action(a, (struct ure_spawn_action){.kind = URE_SPAWN_CLOSE, .to = fd}, ""); }
int posix_spawn_file_actions_addclosefrom_np(posix_spawn_file_actions_t *a, int fd) { return action(a, (struct ure_spawn_action){.kind = URE_SPAWN_CLOSE_FROM, .to = fd}, ""); }
int posix_spawn_file_actions_addopen(posix_spawn_file_actions_t *restrict a, int fd, const char *restrict path, int flags, mode_t mode) { return action(a, (struct ure_spawn_action){.kind = URE_SPAWN_OPEN, .to = fd, .flags = flags, .mode = mode}, path); }
int posix_spawn_file_actions_addchdir(posix_spawn_file_actions_t *restrict a, const char *restrict path) { return action(a, (struct ure_spawn_action){.kind = URE_SPAWN_CHDIR}, path); }
/* Of the attributes only the group changes something: a program started this way has no handlers and ignores nothing. It cannot hold signals back from the start. */
int posix_spawnattr_setpgroup(posix_spawnattr_t *a, pid_t g) { a->group = g; return 0; }
int posix_spawnattr_getpgroup(const posix_spawnattr_t *restrict a, pid_t *restrict g) { *g = a->group; return 0; }
int posix_spawnattr_init(posix_spawnattr_t *a) { *a = (posix_spawnattr_t){0}; return 0; }
int posix_spawnattr_destroy(posix_spawnattr_t *a) { (void)a; return 0; }
int posix_spawnattr_setflags(posix_spawnattr_t *a, short f) { a->flags = f; return 0; }
int posix_spawnattr_getflags(const posix_spawnattr_t *restrict a, short *restrict f) { *f = a->flags; return 0; }
int posix_spawnattr_setsigmask(posix_spawnattr_t *restrict a, const sigset_t *restrict s) { (void)a; return *s ? ENOTSUP : 0; }
int posix_spawnattr_setsigdefault(posix_spawnattr_t *restrict a, const sigset_t *restrict s) { (void)a; (void)s; return 0; }

int execve(const char *path, char *const argv[], char *const env[]) {
  size_t argv_length, env_length;
  char *a = pack(argv, &argv_length), *e = pack(env, &env_length), *cwd = getcwd(NULL, 0);
  int r = a && e && cwd ? ure_exec(path, strlen(path), a, argv_length, e, env_length, cwd, strlen(cwd)) : -ENOMEM;
  free(a); free(e); free(cwd);
  return result(r);
}
int execv(const char *path, char *const argv[]) { return execve(path, argv, environ); }
/* As POSIX wants it, a text file that names no interpreter goes to the shell. */
static int try(const char *path, char *const argv[], char *const env[]) {
  execve(path, argv, env);
  if (errno != ENOEXEC) return -1;
  int fd = open(path, O_RDONLY), binary = 1;
  char head[64];
  ssize_t length = fd < 0 ? -1 : read(fd, head, sizeof head);
  if (length >= 0) binary = memchr(head, 0, length) != NULL;
  close(fd);
  errno = ENOEXEC;
  if (binary) return -1;
  size_t n = 0;
  while (argv[n]) n++;
  char *args[n + 3];
  args[0] = "sh"; args[1] = (char *)path;
  for (size_t i = 1; i <= n; i++) args[i + 1] = argv[i];
  if (!n) args[2] = NULL;
  return execve(SHELL, args, env);
}
int execvpe(const char *file, char *const argv[], char *const env[]) {
  if (!*file) { errno = ENOENT; return -1; }
  if (strchr(file, '/')) return try(file, argv, env);
  const char *path = getenv("PATH");
  int denied = 0;
  if (!path) path = "/usr/bin:/system/bin";
  for (const char *p = path, *end;; p = end + 1) {
    end = strchrnul(p, ':');
    char full[end - p + strlen(file) + 3];
    sprintf(full, "%.*s/%s", end == p ? 1 : (int)(end - p), end == p ? "." : p, file);
    try(full, argv, env);
    if (errno == EACCES) denied = 1; else if (errno != ENOENT && errno != ENOTDIR) return -1;
    if (!*end) break;
  }
  errno = denied ? EACCES : ENOENT;
  return -1;
}
int execvp(const char *file, char *const argv[]) { return execvpe(file, argv, environ); }
#define LIST(first, last, call) \
  va_list list; \
  size_t n = 1; \
  va_start(list, first); \
  while (va_arg(list, char *)) n++; \
  va_end(list); \
  char *argv[n + 1]; \
  argv[0] = (char *)first; \
  va_start(list, first); \
  for (size_t i = 1; i <= n; i++) argv[i] = va_arg(list, char *); \
  last \
  va_end(list); \
  return call;
int execl(const char *path, const char *arg, ...) { LIST(arg, , execv(path, argv)) }
int execlp(const char *file, const char *arg, ...) { LIST(arg, , execvp(file, argv)) }
int execle(const char *path, const char *arg, ...) { LIST(arg, char **env = va_arg(list, char **);, execve(path, argv, env)) }

/* ---- Through the shell ---- */
static int shell(pid_t *pid, const char *command, const posix_spawn_file_actions_t *a) { char *argv[] = {"sh", "-c", (char *)command, NULL}; return posix_spawn(pid, SHELL, a, NULL, argv, environ); }
int system(const char *command) {
  pid_t p;
  int s;
  if (!command) return 1;
  int e = shell(&p, command, NULL);
  if (e) { errno = e; return -1; }
  return waitpid(p, &s, 0) < 0 ? -1 : s;
}
static struct stream { FILE *file; pid_t pid; struct stream *next; } *streams;
FILE *popen(const char *command, const char *mode) {
  int fds[2], writes = *mode == 'w', e = 0;
  if (*mode != 'r' && !writes) { errno = EINVAL; return NULL; }
  struct stream *s = malloc(sizeof *s);
  if (!s || pipe(fds) < 0) { free(s); return NULL; }
  posix_spawn_file_actions_t a;
  posix_spawn_file_actions_init(&a);
  posix_spawn_file_actions_addclose(&a, fds[writes]);
  if (!(e = posix_spawn_file_actions_adddup2(&a, fds[!writes], !writes))) e = shell(&s->pid, command, &a);
  posix_spawn_file_actions_destroy(&a);
  close(fds[!writes]);
  fcntl(fds[writes], F_SETFD, FD_CLOEXEC);
  s->file = e ? NULL : fdopen(fds[writes], writes ? "w" : "r");
  if (!s->file) { close(fds[writes]); free(s); if (e) errno = e; return NULL; }
  s->next = streams; streams = s;
  return s->file;
}
int pclose(FILE *f) {
  for (struct stream **p = &streams, *s; (s = *p); p = &s->next) {
    if (s->file != f) continue;
    int status;
    pid_t pid = s->pid;
    *p = s->next; free(s); fclose(f);
    return waitpid(pid, &status, 0) < 0 ? -1 : status;
  }
  errno = EBADF;
  return -1;
}
