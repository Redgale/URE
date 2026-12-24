/* Symbolic links. Prints the same on Linux. Works in a new folder below the current one. */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
/* Its text is another one in other C libraries. */
#define strerror(e) ((e) == ELOOP ? "ELOOP" : strerror(e))
#define SAY(...) (printf(__VA_ARGS__), fflush(stdout))
#define TRY(e) do { errno = 0; long r = (e); SAY("%s: %ld %s\n", #e, r < 0 ? r : 0, r < 0 ? strerror(errno) : "-"); } while (0)
static const char *kind(mode_t m) { return S_ISLNK(m) ? "link" : S_ISDIR(m) ? "folder" : S_ISREG(m) ? "file" : "?"; }
static void show(const char *p)
{
	struct stat s, l; int a = stat(p, &s), b = lstat(p, &l); char to[99] = "-"; long n = readlink(p, to, sizeof to - 1); if (n >= 0) to[n] = 0;
	SAY("%s: %s, itself %s", p, a ? "nothing" : kind(s.st_mode), b ? "nothing" : kind(l.st_mode)); if (!b && S_ISLNK(l.st_mode)) SAY(" of %ld to %s", (long)l.st_size, to); SAY("\n");
}
static void put(const char *p, const char *t) { FILE *f = fopen(p, "w"); if (!f) { SAY("%s: %s\n", p, strerror(errno)); return; } fputs(t, f); fclose(f); }
static void get(const char *p) { char b[99] = ""; FILE *f = fopen(p, "r"); if (!f) { SAY("%s: %s\n", p, strerror(errno)); return; } if (!fgets(b, sizeof b, f)) *b = 0; fclose(f); SAY("%s has %s\n", p, b); }
static int by_name(const struct dirent **a, const struct dirent **b) { return strcmp((*a)->d_name, (*b)->d_name); }

int main(void)
{
	char dir[] = "new", root[PATH_MAX], path[PATH_MAX + 99]; if (mkdir(dir, 0777) || chdir(dir) || !getcwd(root, sizeof root)) return 1;
	mkdir("d", 0777); mkdir("d/e", 0777); put("d/f", "text");
	TRY(symlink("d/f", "l")); TRY(symlink("d", "dl")); TRY(symlink("e/../f", "d/up")); TRY(symlink("new", "dead")); TRY(symlink("round", "round")); TRY(symlink("x", "l")); TRY(symlink("", "none")); TRY(symlink("x", "no/l"));
	snprintf(path, sizeof path, "%s/d", root); TRY(symlink(path, "whole"));
	show("l"); show("dl"); show("dl/"); show("dl/f"); show("d/up"); show("dead"); show("round"); show("d/f");
	get("l"); get("dl/up"); get("whole/f"); get("round"); get("dead"); put("dead", "made"); get("new"); put("l", "other"); get("d/f");
	TRY(open("l", O_RDONLY | O_NOFOLLOW)); TRY(open("dl/f", O_RDONLY | O_NOFOLLOW)); TRY(open("dl", O_RDONLY | O_DIRECTORY | O_NOFOLLOW)); TRY(open("dead", O_WRONLY | O_CREAT | O_EXCL, 0666)); TRY(readlink("d", path, 9)); TRY(readlink("gone", path, 9));
	char few[3] = "??"; SAY("cut: %ld %.2s\n", (long)readlink("whole", few, 1), few);
	struct dirent **l; int n = scandir(".", &l, 0, by_name); for (int i = 0; i < n; i++) SAY("%s %d\n", l[i]->d_name, l[i]->d_type);
	SAY("real: %s\n", realpath("dl/up", path) ? path + strlen(root) : strerror(errno)); SAY("real round: %s\n", realpath("round", path) ? path : strerror(errno));
	TRY(chdir("dl/e")); SAY("in %s\n", getcwd(path, sizeof path) + strlen(root)); TRY(chdir("../..")); SAY("in %s.\n", getcwd(path, sizeof path) + strlen(root));
	struct stat s; struct timespec t[2] = { { 1000, 0 }, { 5000, 0 } }; TRY(utimensat(AT_FDCWD, "l", t, AT_SYMLINK_NOFOLLOW)); lstat("l", &s); SAY("time of it %ld", (long)s.st_mtime); stat("l", &s); SAY(", of the other %s\n", s.st_mtime == 5000 ? "too" : "not");
	TRY(mkdir("dl", 0777)); TRY(rmdir("dl")); TRY(rmdir("dl/")); TRY(unlink("d")); TRY(rename("l", "d/l2")); show("l"); show("d/l2"); TRY(rename("new", "dl")); show("dl"); show("d"); TRY(rename("d", "dead")); TRY(rename("whole", "d")); TRY(rename("d", "g")); show("g/l2"); show("g/up"); get("g/up");
	TRY(access("round", F_OK)); TRY(access("g/l2", F_OK)); TRY(faccessat(AT_FDCWD, "g/l2", F_OK, AT_SYMLINK_NOFOLLOW)); int g = open("g", O_RDONLY | O_DIRECTORY); TRY(symlinkat("f", g, "at")); TRY(unlinkat(g, "at", 0)); TRY(fstatat(g, "up", &s, AT_SYMLINK_NOFOLLOW)); SAY("%s\n", kind(s.st_mode)); close(g);
	/* The way up from a folder that is not there leads nowhere, and what is no folder has nothing behind its slash. */
	mkdir("here", 0777); close(open("file", O_CREAT | O_WRONLY, 0666)); TRY(access("here/../file", F_OK)); TRY(access("gone/../file", F_OK)); TRY(access("here/gone/../../file", F_OK)); TRY(access("file/../file", F_OK)); TRY(access("file/", F_OK)); TRY(chmod("gone/../file", 0644)); TRY(open("gone/../new", O_CREAT | O_WRONLY, 0666)); TRY(open("gone/..", O_RDONLY)); TRY(chdir("gone/.."));
	char b[9]; TRY(readlink("file/", b, 9)); TRY(readlink("file", b, 9)); TRY(readlink("here/", b, 9)); TRY(link("file", "here/")); TRY(symlink("file", "here/")); TRY(link("file", "not/")); TRY(symlink("file", "not/")); TRY(link("file", "not/there")); TRY(unlink("file/")); TRY(rename("file", "not/")); TRY(mkdir("here/", 0777)); TRY(mkdir("other/", 0777)); TRY(rmdir("other/")); TRY(rmdir("here/.")); TRY(rmdir("here/..")); TRY(unlink("file")); TRY(rmdir("here"));
	TRY(rename("/no-such-folder/a", "b")); TRY(utimensat(AT_FDCWD, "/no-such-folder/a", 0, 0)); TRY(mkdir("/no-such-folder/a", 0777)); TRY(unlink("/no-such-folder/a")); TRY(symlink("a", "/no-such-folder/a")); TRY(truncate("/no-such-folder/a", 0)); TRY(chmod("/no-such-folder/a", 0777)); TRY(stat("/no-such-folder/a", &s)); TRY(rmdir("/no-such-folder/a")); TRY(chdir("/no-such-folder/a"));
	TRY(rmdir("g")); TRY(unlink("g/l2")); TRY(unlink("g/up")); TRY(unlink("g/f")); TRY(rmdir("g/e")); TRY(rmdir("g"));
	TRY(unlink("dead")); TRY(unlink("dl")); TRY(unlink("round")); TRY(unlink("whole")); TRY(chdir("..")); TRY(rmdir(dir));
	return 0;
}
