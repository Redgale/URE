/* Watching files and directories (inotify). Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static int w; static unsigned cookies[8]; static int known;
static void show(const char *what) {
  static const struct { unsigned bit; const char *name; } names[] = {{IN_ACCESS, "ACCESS"}, {IN_MODIFY, "MODIFY"}, {IN_ATTRIB, "ATTRIB"}, {IN_CLOSE_WRITE, "CLOSE_WRITE"}, {IN_CLOSE_NOWRITE, "CLOSE_NOWRITE"}, {IN_OPEN, "OPEN"}, {IN_MOVED_FROM, "MOVED_FROM"},
    {IN_MOVED_TO, "MOVED_TO"}, {IN_CREATE, "CREATE"}, {IN_DELETE, "DELETE"}, {IN_DELETE_SELF, "DELETE_SELF"}, {IN_MOVE_SELF, "MOVE_SELF"}, {IN_IGNORED, "IGNORED"}, {IN_ISDIR, "ISDIR"}, {IN_Q_OVERFLOW, "OVERFLOW"}};
  char b[4096] __attribute__((aligned(8))); printf("%s:", what);
  for (ssize_t n; (n = read(w, b, sizeof b)) > 0;)
    for (char *p = b; p < b + n;) {
      struct inotify_event *e = (void *)p; printf(" %d", e->wd);
      for (size_t i = 0; i < sizeof names / sizeof *names; i++) if (e->mask & names[i].bit) printf("|%s", names[i].name);
      if (e->len) printf("(%s)", e->name);
      if (e->cookie) { int i = 0; while (i < known && cookies[i] != e->cookie) i++; if (i == known) cookies[known++] = e->cookie; printf("#%d", i); }
      p += sizeof *e + e->len;
    }
  printf("\n"); fflush(stdout);
}
static void put(const char *f, const char *text) { int d = open(f, O_WRONLY | O_CREAT | O_TRUNC, 0644); if (write(d, text, strlen(text)) < 0) perror(f); close(d); }

int main(void) {
  char b[64]; int d;
  w = inotify_init1(IN_NONBLOCK | IN_CLOEXEC); mkdir("d", 0755); mkdir("d/sub", 0755); mkdir("e", 0755); put("d/old", "x");
  int all = inotify_add_watch(w, "d", IN_ALL_EVENTS); printf("watches %d", all); int one = inotify_add_watch(w, "d/old", IN_ALL_EVENTS); printf(" %d\n", one);
  errno = 0; d = inotify_add_watch(w, "nothing", IN_CREATE); printf("missing %d %s\n", d, strerror(errno)); d = inotify_add_watch(w, "d/old", IN_CREATE | IN_ONLYDIR); printf("not a directory %d %s\n", d, strerror(errno));
  d = inotify_add_watch(1, "d", IN_CREATE); printf("wrong descriptor %d %s\n", d, strerror(errno));
  d = read(w, b, sizeof b); printf("nothing yet %d %s\n", d, strerror(errno));

  d = open("d/new", O_WRONLY | O_CREAT, 0644); show("create"); if (write(d, "ab", 2) + write(d, "cd", 2) != 4) return 1; show("write twice"); close(d); show("close");
  d = open("d/new", O_RDONLY); show("open"); if (read(d, b, 9) != 4) return 1; close(d); show("read and close");
  truncate("d/new", 1); show("truncate"); utimensat(AT_FDCWD, "d/new", (struct timespec[2]){{1, 0}, {1, 0}}, 0); show("time");
  put("d/old", "y"); show("write over"); rename("d/new", "d/newer"); show("rename"); rename("d/newer", "e/out"); show("out"); rename("e/out", "d/in"); show("in");
  mkdir("d/dir", 0755); show("mkdir"); rmdir("d/dir"); show("rmdir"); rename("d/sub", "d/sub2"); show("rename a directory"); put("d/sub2/deep", "z"); show("deeper");
  rename("d/old", "d/moved"); show("rename the watched file"); put("d/moved", "q"); show("write to it"); symlink("in", "d/link"); show("link");
  d = inotify_add_watch(w, "d/moved", IN_MODIFY); printf("again %d\n", d); put("d/moved", "q"); show("only changes");
  rename("d/in", "d/moved"); show("rename over it"); unlink("d/moved"); show("unlink");

  int only = inotify_add_watch(w, "e", IN_CREATE | IN_ONESHOT); printf("one shot %d\n", only); put("e/1", ""); put("e/2", ""); show("once");
  only = inotify_add_watch(w, "e", IN_DELETE); printf("next %d\n", only); unlink("e/1"); int left = -1; ioctl(w, FIONREAD, &left); printf("waiting %d\n", left); errno = 0; d = read(w, b, 8); printf("too small %d %s\n", d, strerror(errno)); show("delete");
  d = inotify_rm_watch(w, all); printf("remove %d", d); d = inotify_rm_watch(w, all); printf(" %d %s\n", d, strerror(errno)); show("removed"); put("d/unseen", ""); show("not watched");

  /* Another process, and poll. */
  struct pollfd p = {.fd = w, .events = POLLIN}; printf("poll %d", poll(&p, 1, 50)); fflush(stdout);
  if (!fork()) { usleep(100000); unlink("e/2"); _exit(0); }
  d = poll(&p, 1, 5000); printf(" %d\n", d); wait(0); show("a child"); rmdir("e"); show("the directory itself"); close(w);
  return 0;
}
