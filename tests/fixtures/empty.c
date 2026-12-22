/* No call takes an empty path for the current folder. */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>
#define TRY(x, bad) do { errno = 0; int r = (x) == bad; printf("%s %s\n", #x, r && errno == ENOENT ? "ENOENT" : r ? "another error" : "worked"); } while (0)
int main() {
  struct stat s; char b[9];
  TRY(stat("", &s), -1); TRY(lstat("", &s), -1); TRY(fstatat(AT_FDCWD, "", &s, 0), -1); TRY(open("", O_RDONLY), -1); TRY(creat("", 0600), -1);
  TRY(opendir(""), NULL); TRY(access("", F_OK), -1); TRY(chdir(""), -1); TRY(readlink("", b, 9), -1); TRY(mkdir("", 0755), -1); TRY(unlink(""), -1);
  TRY(rmdir(""), -1); TRY(rename("", "x"), -1); TRY(chmod("", 0644), -1); TRY(symlink("", "x"), -1); TRY(symlink("a", ""), -1); TRY(truncate("", 0), -1); TRY(link("", "x"), -1);
  TRY(utimensat(AT_FDCWD, "", 0, 0), -1);
  int d = open(".", O_RDONLY); TRY(fstatat(d, "", &s, 0), -1); TRY(openat(d, "", O_RDONLY), -1); TRY(openat(d, ".", O_RDONLY), -1);
}
