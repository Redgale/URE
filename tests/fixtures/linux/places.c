/* What is opened only as a place (O_PATH): links themselves, named pipes, devices. And what the system says about its file systems. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <mntent.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <sys/un.h>
#include <unistd.h>
#define TRY(e) ({ errno = 0; long r_ = (e); printf("%s: %ld %d\n", #e, r_ > 0 ? 1 : r_, r_ < 0 ? errno : 0); fflush(stdout); r_; })
static int mode(const char *p) { struct stat s; return lstat(p, &s) ? -errno : (int)s.st_mode; }
static void place(const char *p) {
  char b[99], at[40]; struct stat s, t; int f = TRY(open(p, O_PATH | O_NOFOLLOW | O_CLOEXEC)); if (f < 0) return;
  if (fstat(f, &s) || lstat(p, &t)) puts("lost"); printf("%s: %o same %d\n", p, s.st_mode, s.st_ino == t.st_ino && s.st_dev == t.st_dev && s.st_rdev == t.st_rdev);
  long n = readlinkat(f, "", b, sizeof b); printf("leads to %.*s\n", n < 0 ? 0 : (int)n, b); TRY(read(f, b, 1)); TRY(write(f, b, 1)); /* musl's own fchmod() tries /proc after this answer. */ TRY(syscall(SYS_fchmod, f, 0600));
  snprintf(at, sizeof at, "/proc/self/fd/%d", f); if (!S_ISCHR(s.st_mode)) { TRY(chmod(at, 0640)); printf("now %o\n", mode(p)); }
  int g = TRY(dup(f)); TRY(close(g)); TRY(close(f));
}
static void device(const char *p) { struct stat s, t; int f = open(p, O_RDONLY); printf("%s opened is the same: %d\n", p, f >= 0 && !fstat(f, &s) && !stat(p, &t) && s.st_ino == t.st_ino && s.st_dev == t.st_dev && s.st_rdev == t.st_rdev); close(f); }
int main(void) {
  umask(022); close(open("file", O_CREAT | O_WRONLY, 0644)); mkdir("dir", 0755); mkfifo("pipe", 0644); symlink("file", "link"); symlink("dir", "to-dir"); symlink("nowhere", "dead");
  struct sockaddr_un a = { .sun_family = AF_UNIX, .sun_path = "socket" }; int k = socket(AF_UNIX, SOCK_STREAM, 0); bind(k, (void *)&a, sizeof a); chmod("socket", 0755);
  place("file"); place("dir"); place("pipe"); place("link"); place("to-dir"); place("dead"); place("socket"); place("/dev/null"); place("none");
  TRY(fchmodat(AT_FDCWD, "file", 0600, AT_SYMLINK_NOFOLLOW)); TRY(open("link", O_RDONLY | O_NOFOLLOW)); TRY(open("link", O_PATH | O_NOFOLLOW | O_DIRECTORY)); TRY(open("to-dir", O_PATH | O_NOFOLLOW | O_DIRECTORY));
  int f = open("link", O_PATH); struct stat s; fstat(f, &s); printf("followed: %o\n", s.st_mode); close(f);
  device("/dev/null"); device("/dev/zero"); device("/dev/full"); device("/dev/random"); device("/dev/urandom");
  f = open("file", O_WRONLY); write(f, "text", 4); fsync(f); fstat(f, &s); printf("blocks of 4 KB: %d\n", s.st_blocks > 0 && s.st_blocks % 8 == 0); close(f);
  FILE *m = setmntent("/proc/self/mounts", "r"); struct mntent *e; int root = 0; while (m && (e = getmntent(m))) root += !strcmp(e->mnt_dir, "/"); printf("/ is mounted: %d\n", root > 0);
  /* The number of its device is that of its files (proc_pid_mountinfo(5)). */
  m = fopen("/proc/self/mountinfo", "r"); char line[4096], dir[4096]; unsigned x, y, found = 0; stat("/", &s);
  while (m && fgets(line, sizeof line, m)) if (sscanf(line, "%*d %*d %u:%u %*s %4095s", &x, &y, dir) == 3 && !strcmp(dir, "/") && strstr(line, " - ")) found |= makedev(x, y) == s.st_dev;
  printf("and its device is known: %d\n", found);
  for (const char **p = (const char *[]){ "file", "pipe", "link", "to-dir", "dead", "socket", 0 }; *p; p++) unlink(*p); TRY(rmdir("dir"));
  return 0;
}
