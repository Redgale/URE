/* Who may do what with files: modes, umask, and what follows from them. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#define TRY(e) ({ errno = 0; long r_ = (e); printf("%s: %ld %d\n", #e, r_ > 0 ? 1 : r_, r_ < 0 ? errno : 0); fflush(stdout); r_; })
static int mode(const char *p) { struct stat s; return lstat(p, &s) ? -errno : (int)s.st_mode; }
#define MODE(p) printf("%s %o\n", p, mode(p))
static void put(const char *p, const char *text, int m) { int f = open(p, O_CREAT | O_WRONLY | O_TRUNC, m); if (f < 0) { printf("%s cannot be written: %d\n", p, errno); return; } if (write(f, text, strlen(text)) < 0) puts("not written"); close(f); }
static int run(const char *p, int how) { int st; fflush(stdout); pid_t c = vfork(); if (!c) { if (how) execl(p, p, "umask", (char *)0); else execl(p, p, (char *)0); _exit(100 + (errno == EACCES ? 1 : errno == ENOENT ? 2 : 3)); } waitpid(c, &st, 0); return WEXITSTATUS(st); }

int main(int argc, char **argv) {
  if (argc > 1) { mode_t m = umask(0); printf("a child's umask %o\n", m); return 0; }
  int f; char b[8];
  printf("umask %o\n", umask(022)); umask(022);
  put("plain", "x", 0666); MODE("plain"); put("private", "x", 0600); MODE("private"); put("program", "x", 0777); MODE("program");
  TRY(mkdir("d", 0777)); MODE("d"); TRY(mkdir("secret", 0700)); MODE("secret"); umask(077); put("masked", "x", 0666); MODE("masked"); TRY(mkdir("md", 0777)); MODE("md"); umask(0); put("open", "x", 0666); MODE("open"); umask(022);
  put("plain", "y", 0600); MODE("plain");

  TRY(chmod("plain", 0640)); MODE("plain"); f = open("plain", O_RDWR); TRY(fchmod(f, 04755)); MODE("plain"); struct stat s; fstat(f, &s); printf("open: %o\n", s.st_mode); TRY(fchmodat(AT_FDCWD, "plain", 0644, 0)); MODE("plain"); TRY(chmod("none", 0644)); TRY(chmod("d", 01777)); MODE("d"); TRY(chmod("d", 0755)); close(f);
  TRY(symlink("plain", "link")); TRY(chmod("link", 0600)); MODE("plain"); MODE("link"); TRY(chmod("plain", 0100644)); MODE("plain");

  /* What the owner may not do. */
  put("fixed", "text", 0444); MODE("fixed"); TRY(open("fixed", O_WRONLY)); TRY(open("fixed", O_RDWR)); TRY(open("fixed", O_RDONLY | O_TRUNC)); f = TRY(open("fixed", O_RDONLY)); TRY(read(f, b, 8)); close(f); TRY(truncate("fixed", 0)); TRY(access("fixed", W_OK)); TRY(access("fixed", R_OK)); TRY(access("fixed", X_OK)); TRY(access("fixed", F_OK));
  f = TRY(open("born", O_CREAT | O_RDWR, 0)); TRY(write(f, "x", 1)); MODE("born"); close(f); TRY(open("born", O_RDONLY)); TRY(access("born", R_OK)); TRY(rename("born", "moved")); MODE("moved"); MODE("born"); put("born", "x", 0666); MODE("born");
  TRY(rename("moved", "born")); MODE("born"); TRY(unlink("born")); put("born", "x", 0666); MODE("born"); TRY(unlink("fixed"));

  TRY(mkdir("d/in", 0750)); put("d/in/f", "x", 0600); TRY(rename("d", "e")); MODE("e/in"); MODE("e/in/f");
  TRY(chmod("e", 0555)); put("e/new", "x", 0644); TRY(mkdir("e/new", 0755)); TRY(unlink("e/in/f")); TRY(rmdir("e/in")); TRY(rename("e/in", "in")); TRY(symlink("x", "e/l")); TRY(access("e", W_OK)); TRY(chmod("e", 0644)); TRY(open("e/in", O_RDONLY | O_DIRECTORY)); MODE("e/in"); TRY(chdir("e")); TRY(chmod("e", 0300)); TRY(open("e", O_RDONLY | O_DIRECTORY)); MODE("e/in"); TRY(chmod("e", 0755)); TRY(rmdir("e/in")); TRY(rmdir("e"));

  /* Programs. */
  put("script", "#!/bin/sh\nexit 7\n", 0755); printf("%d\n", run("./script", 0)); TRY(access("script", X_OK)); TRY(chmod("script", 0644)); TRY(access("script", X_OK)); printf("%d\n", run("./script", 0)); TRY(chmod("script", 0300)); TRY(chmod("script", 0700)); printf("%d\n", run("./script", 0));
  umask(027); printf("%d\n", run("/proc/self/exe", 1)); printf("umask %o\n", umask(022));
  put("tmp", "x", 0600); TRY(chmod("tmp", 0400)); TRY(rename("tmp", "script")); MODE("script");
  return 0;
}
