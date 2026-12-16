/* The parts of POSIX about processes that wasi-libc leaves out, on top of URE's system calls. Linked as libure.a.
   There is no fork: a program is started with posix_spawn, popen or system. Of a program's descriptors, only 0, 1 and 2
   are passed on. */
#include <errno.h>
#include <fcntl.h>
#include <pwd.h>
#include <signal.h>
#include <spawn.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define IMPORT(name) __attribute__((import_module("ure_v0"), import_name(name)))
IMPORT("spawn") int ure_spawn(const char *argv, size_t argv_length, const char *env, size_t env_length, const char *cwd, size_t cwd_length, const int stdio[3]);
IMPORT("wait") int ure_wait(const pid_t *pids, size_t count, int block, int *status);
IMPORT("kill") int ure_kill(pid_t, int);
IMPORT("getpid") int ure_getpid(void);
IMPORT("pipe") int ure_pipe(int fds[2]);
IMPORT("dup") int ure_dup(int fd, int to);

extern char **environ;
static const char SHELL[] = "/system/bin/sh";
static int result(int r) { if (r >= 0) return r; errno = -r; return -1; }

pid_t getpid(void) { return ure_getpid(); }
int pipe(int fds[2]) { return result(ure_pipe(fds)); }
int dup(int fd) { return result(ure_dup(fd, -1)); }
int dup2(int fd, int to) { if (to < 0) { errno = EBADF; return -1; } return result(ure_dup(fd, to)); }
int kill(pid_t pid, int s) { return s && pid == getpid() ? raise(s) : result(ure_kill(pid, s)); }

/* ---- Children that nobody has waited for yet ---- */
static pid_t *children;
static size_t count, room;
static int remember(pid_t p) {
  if (count == room) {
    pid_t *more = realloc(children, (room + 16) * sizeof *more);
    if (!more) return ENOMEM;
    children = more; room += 16;
  }
  children[count++] = p;
  return 0;
}
pid_t waitpid(pid_t pid, int *status, int options) {
  int s = 0;
  pid_t one = pid, r = ure_wait(pid > 0 ? &one : children, pid > 0 ? 1 : count, !(options & WNOHANG), &s);
  if (r <= 0) return result(r);
  size_t i = 0;
  while (i < count && children[i] != r) i++;
  if (i == count) { errno = ECHILD; return -1; } /* waited for already */
  children[i] = children[--count];
  if (status) *status = s;
  return r;
}
pid_t wait(int *status) { return waitpid(-1, status, 0); }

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
static int start(pid_t *pid, const char *file, char *const argv[], char *const env[], const int stdio[3]) {
  size_t n = 0, argv_length, env_length;
  while (argv[n]) n++;
  char **args = malloc((n + 2) * sizeof *args), *cwd = getcwd(NULL, 0), *a = NULL, *e = NULL;
  int r = -ENOMEM;
  if (args && cwd) {
    args[0] = (char *)file; args[1] = NULL;
    for (size_t i = 1; i < n; i++) { args[i] = argv[i]; args[i + 1] = NULL; }
    a = pack(args, &argv_length); e = pack(env ? env : environ, &env_length);
    if (a && e) r = ure_spawn(a, argv_length, e, env_length, cwd, strlen(cwd), stdio);
  }
  free(args); free(cwd); free(a); free(e);
  if (r < 0) return -r;
  if (pid) *pid = r;
  return remember(r);
}
static int spawn(pid_t *pid, const char *file, const posix_spawn_file_actions_t *actions, char *const argv[], char *const env[]) {
  int io[3] = {0, 1, 2}, opened[3], n = 0, error = 0;
  for (struct ure_spawn_action *a = actions ? actions->first : NULL; a && !error; a = a->next) {
    /* Other descriptors are not passed on anyway. */
    if (a->to < 0 || a->to > 2) { if (a->kind != URE_SPAWN_CLOSE) error = ENOTSUP; continue; }
    if (a->kind == URE_SPAWN_DUP) io[a->to] = a->from >= 0 && a->from <= 2 ? io[a->from] : a->from;
    else {
      int fd = n == 3 ? (errno = EMFILE, -1) : open(a->kind == URE_SPAWN_CLOSE ? "/dev/null" : a->path, a->kind == URE_SPAWN_CLOSE ? O_RDWR : a->flags, a->mode);
      if (fd < 0) error = errno; else io[a->to] = opened[n++] = fd;
    }
  }
  if (!error) error = start(pid, file, argv, env, io);
  while (n) close(opened[--n]);
  return error;
}
int posix_spawnp(pid_t *restrict pid, const char *restrict file, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *restrict attr, char *const argv[restrict], char *const env[restrict]) { (void)attr; return spawn(pid, file, actions, argv, env); }
int posix_spawn(pid_t *restrict pid, const char *restrict path, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *restrict attr, char *const argv[restrict], char *const env[restrict]) {
  (void)attr;
  if (strchr(path, '/')) return spawn(pid, path, actions, argv, env);
  char *here = malloc(strlen(path) + 3);
  if (!here) return ENOMEM;
  stpcpy(stpcpy(here, "./"), path);
  int r = spawn(pid, here, actions, argv, env);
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
int posix_spawn_file_actions_addopen(posix_spawn_file_actions_t *restrict a, int fd, const char *restrict path, int flags, mode_t mode) { return action(a, (struct ure_spawn_action){.kind = URE_SPAWN_OPEN, .to = fd, .flags = flags, .mode = mode}, path); }
/* Attributes are about signals, groups and scheduling, which URE does not have. */
int posix_spawnattr_init(posix_spawnattr_t *a) { *a = (posix_spawnattr_t){0}; return 0; }
int posix_spawnattr_destroy(posix_spawnattr_t *a) { (void)a; return 0; }
int posix_spawnattr_setflags(posix_spawnattr_t *a, short f) { a->flags = f; return 0; }
int posix_spawnattr_getflags(const posix_spawnattr_t *restrict a, short *restrict f) { *f = a->flags; return 0; }
int posix_spawnattr_setsigmask(posix_spawnattr_t *restrict a, const sigset_t *restrict s) { (void)a; (void)s; return 0; }
int posix_spawnattr_setsigdefault(posix_spawnattr_t *restrict a, const sigset_t *restrict s) { (void)a; (void)s; return 0; }

/* A program cannot replace itself, so this one stays until the other ends, and then ends the same way. */
static int replace(int error, pid_t pid) {
  int s;
  if (error) { errno = error; return -1; }
  fflush(NULL);
  while (waitpid(pid, &s, 0) < 0 && errno == EINTR) {}
  _exit(WIFEXITED(s) ? WEXITSTATUS(s) : 128 + WTERMSIG(s));
}
int execve(const char *path, char *const argv[], char *const env[]) { pid_t p = 0; int e = posix_spawn(&p, path, NULL, NULL, argv, env); return replace(e, p); }
int execv(const char *path, char *const argv[]) { return execve(path, argv, environ); }
int execvp(const char *file, char *const argv[]) { pid_t p = 0; int e = posix_spawnp(&p, file, NULL, NULL, argv, environ); return replace(e, p); }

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
  if (!(e = posix_spawn_file_actions_adddup2(&a, fds[!writes], !writes))) e = shell(&s->pid, command, &a);
  posix_spawn_file_actions_destroy(&a);
  close(fds[!writes]);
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

/* ---- Users and permissions, which a URE folder does not have: one user owns everything ---- */
uid_t getuid(void) { return 1000; }
uid_t geteuid(void) { return 1000; }
gid_t getgid(void) { return 1000; }
gid_t getegid(void) { return 1000; }
mode_t umask(mode_t m) { static mode_t now = 022; mode_t old = now; now = m & 0777; return old; }
/* There are no permission bits: whatever exists can be started, and changing them only checks that the file exists. */
int libc_access(const char *, int) __asm__("access");
int libc_faccessat(int, const char *, int, int) __asm__("faccessat");
int access(const char *path, int m) { return libc_access(path, m & ~X_OK); }
int faccessat(int dir, const char *path, int m, int flags) { return libc_faccessat(dir, path, m & ~X_OK, flags); }
int chmod(const char *path, mode_t m) { struct stat s; (void)m; return stat(path, &s); }
int fchmod(int fd, mode_t m) { struct stat s; (void)m; return fstat(fd, &s); }
static struct passwd user = {"user", "", 1000, 1000, "", "/home/user", "/system/bin/sh"};
struct passwd *getpwuid(uid_t u) { char *home = getenv("HOME"); if (home && *home) user.pw_dir = home; return u == user.pw_uid ? &user : NULL; }
struct passwd *getpwnam(const char *name) { return strcmp(name, user.pw_name) ? NULL : getpwuid(user.pw_uid); }
char *getlogin(void) { return user.pw_name; }

/* ---- Signals. Handlers run only for signals that a program sends to itself, so blocking is only remembered ---- */
static int valid(int s) { if (s > 0 && s <= 64) return 1; errno = EINVAL; return 0; }
int sigemptyset(sigset_t *s) { *s = 0; return 0; }
int sigfillset(sigset_t *s) { *s = ~0ull; return 0; }
int sigaddset(sigset_t *s, int n) { if (!valid(n)) return -1; *s |= 1ull << (n - 1); return 0; }
int sigdelset(sigset_t *s, int n) { if (!valid(n)) return -1; *s &= ~(1ull << (n - 1)); return 0; }
int sigismember(const sigset_t *s, int n) { return valid(n) ? (*s >> (n - 1)) & 1 : -1; }
int sigprocmask(int how, const sigset_t *restrict set, sigset_t *restrict old) {
  static sigset_t now;
  sigset_t was = now;
  if (set) switch (how) {
    case SIG_BLOCK: now |= *set; break;
    case SIG_UNBLOCK: now &= ~*set; break;
    case SIG_SETMASK: now = *set; break;
    default: errno = EINVAL; return -1;
  }
  if (old) *old = was;
  return 0;
}
int sigaction(int n, const struct sigaction *restrict set, struct sigaction *restrict old) {
  if (!valid(n)) return -1;
  /* There is nothing to tell such a handler. */
  if (set && set->sa_flags & SA_SIGINFO) { errno = ENOTSUP; return -1; }
  void (*was)(int) = signal(n, set ? set->sa_handler : SIG_DFL);
  if (was == SIG_ERR) return -1;
  if (!set) signal(n, was);
  if (old) *old = (struct sigaction){.sa_handler = was};
  return 0;
}

/* ---- Temporary files ---- */
static int unique(char *name, int (*make)(const char *)) {
  static const char letters[] = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  size_t n = strlen(name);
  if (n < 6 || strcmp(name + n - 6, "XXXXXX")) { errno = EINVAL; return -1; }
  for (int tries = 0; tries < 100; tries++) {
    for (size_t i = n - 6; i < n; i++) name[i] = letters[arc4random_uniform(sizeof letters - 1)];
    int r = make(name);
    if (r >= 0 || errno != EEXIST) return r;
  }
  return -1;
}
static int make_file(const char *p) { return open(p, O_RDWR | O_CREAT | O_EXCL, 0600); }
static int make_dir(const char *p) { return mkdir(p, 0700); }
static int is_free(const char *p) { struct stat s; if (stat(p, &s) == 0) { errno = EEXIST; return -1; } return 0; }
int mkstemp(char *name) { return unique(name, make_file); }
char *mkdtemp(char *name) { return unique(name, make_dir) < 0 ? NULL : name; }
char *mktemp(char *name) { if (unique(name, is_free) < 0) *name = 0; return name; }
char *tmpnam(char *to) { static char own[L_tmpnam]; char *p = mktemp(strcpy(to ? to : own, "/tmp/tmp.XXXXXX")); return *p ? p : NULL; }
FILE *tmpfile(void) {
  char name[] = "/tmp/tmp.XXXXXX";
  int fd = mkstemp(name);
  if (fd < 0) return NULL;
  unlink(name);
  FILE *f = fdopen(fd, "w+");
  if (!f) close(fd);
  return f;
}
