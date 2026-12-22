// Several names for one file, sockets as files, and names that are too long. Prints the same on Linux and in URE.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

#define T(x) do { errno = 0; long result = (x); printf("%s: %ld %d\n", #x, result, result < 0 ? errno : 0); } while (0)
static ino_t ino(const char *p) { struct stat s; return lstat(p, &s) ? 0 : s.st_ino; }
static void show(const char *p) {
	struct stat s; char b[99] = "";
	if (lstat(p, &s)) { printf("%s: %d\n", p, errno); return; }
	int f = S_ISREG(s.st_mode) ? open(p, O_RDONLY) : -1;
	if (f >= 0) { if (read(f, b, 98) < 0) b[0] = 0; close(f); }
	printf("%s: %o, %d names, %ld bytes: %s\n", p, s.st_mode, S_ISDIR(s.st_mode) ? 0 : (int)s.st_nlink, S_ISREG(s.st_mode) ? (long)s.st_size : 0, b);
}
static void put(const char *p, const char *text, int how) { int f = open(p, O_WRONLY | O_CREAT | how, 0644); if (f < 0 || write(f, text, strlen(text)) < 0) printf("%s: %d\n", p, errno); close(f); }
static void times(const char *p) { struct stat s; if (stat(p, &s)) { printf("%s: %d\n", p, errno); return; } printf("%s: read %lld.%03ld, changed %lld.%03ld\n", p, (long long)s.st_atim.tv_sec, s.st_atim.tv_nsec / 1000000, (long long)s.st_mtim.tv_sec, s.st_mtim.tv_nsec / 1000000); }
static volatile int signals;
static void caught(int s) { signals += s == SIGXFSZ; }

int main(void) {
	put("a", "one", 0); mkdir("d", 0755);
	T(link("a", "b")); T(link("a", "d/c")); T(link("b", "e")); show("a"); show("b"); show("d/c"); printf("same file: %d\n", ino("a") == ino("b") && ino("b") == ino("d/c"));
	put("b", " two", O_APPEND); show("a"); show("d/c"); T(chmod("d/c", 0600)); show("a");
	T(link("a", "b")); T(link("none", "x")); T(link("a", "none/x")); T(link("d", "x")); T(link("a", "a/x")); T(link("b/x", "x"));
	// The first name goes, the file stays.
	int f = open("a", O_RDWR); struct stat s; ino_t was = ino("a");
	T(unlink("a")); show("a"); show("b"); printf("still: %d\n", ino("b") == was); T(pwrite(f, "ONE", 3, 0)); show("d/c"); fstat(f, &s); printf("open: %d names\n", (int)s.st_nlink);
	// Moves, also onto another name of the same file, which does nothing.
	T(rename("b", "b2")); show("b2"); T(rename("b2", "e")); show("b2"); show("e"); T(rename("d", "D")); show("D/c"); put("new", "new", 0); T(rename("new", "b2")); show("b2"); show("e"); show("D/c");
	T(mkdir("n", 0755)); T(rename("n", "e")); T(rename("e", "n")); T(rmdir("n")); T(rmdir("D")); T(unlink("D/c")); T(rmdir("D")); show("e"); T(unlink("b2")); T(unlink("e"));
	fstat(f, &s); printf("open: %d names, %ld bytes\n", (int)s.st_nlink, (long)s.st_size); T(ftruncate(f, 2)); close(f); T(rmdir("n"));
	// What replaces one name leaves the others alone.
	put("p", "old", 0); T(link("p", "q")); put("r", "young", 0); T(rename("r", "p")); show("p"); show("q"); T(unlink("p")); T(unlink("q"));
	// A link to a symbolic link is one itself.
	T(symlink("away", "s")); T(link("s", "t")); char to[9] = ""; T(readlink("t", to, 8)); puts(to); T(unlink("s")); T(unlink("t")); T(linkat(AT_FDCWD, "/", AT_FDCWD, "x", 0));
	// Descriptors by their name in /proc: how O_TMPFILE's files get one.
	f = open("u", O_RDWR | O_CREAT, 0644); char p[40]; sprintf(p, "/proc/self/fd/%d", f); T(linkat(AT_FDCWD, p, AT_FDCWD, "v", AT_SYMLINK_FOLLOW)); show("v"); close(f); T(unlink("u")); T(unlink("v"));
	// A socket is a file of its own kind, until somebody removes it.
	struct sockaddr_un at = { AF_UNIX, "sock" }; f = socket(AF_UNIX, SOCK_STREAM, 0); umask(027); T(bind(f, (void *)&at, sizeof at)); show("sock"); T(open("sock", O_RDONLY)); T(chmod("sock", 0600)); show("sock");
	DIR *d = opendir("."); for (struct dirent *e; (e = readdir(d));) if (!strcmp(e->d_name, "sock")) printf("listed %d\n", e->d_type); closedir(d);
	int g = socket(AF_UNIX, SOCK_STREAM, 0); T(bind(g, (void *)&at, sizeof at)); T(listen(f, 1)); T(connect(g, (void *)&at, sizeof at)); close(g); close(f); show("sock"); g = socket(AF_UNIX, SOCK_STREAM, 0); T(connect(g, (void *)&at, sizeof at));
	T(rename("sock", "sock2")); show("sock2"); T(unlink("sock2")); T(connect(g, (void *)&at, sizeof at)); put("plain", "", 0); strcpy(at.sun_path, "plain"); T(connect(g, (void *)&at, sizeof at)); T(unlink("plain")); T(mknod("k", S_IFSOCK | 0666, 0)); show("k"); T(unlink("k"));
	// Names.
	char l[5000]; memset(l, 'n', 255); l[255] = 0; T(mkdir(l, 0755)); T(rmdir(l)); l[255] = 'n'; l[256] = 0; T(mkdir(l, 0755)); T(open(l, O_RDONLY)); T(access(l, F_OK));
	for (int i = 0; i < 4998; i++) l[i] = i % 2 ? '/' : '.'; l[4094] = 0; T(access(l, F_OK)); l[4094] = '/'; l[4096] = 0; T(access(l, F_OK));
	T(mkdir("/proc/new", 0755)); T(open("/proc/new", O_CREAT | O_WRONLY, 0644));
	// Times: read and changed, also before 1970 and after 2038.
	put("t1", "x", 0); T(link("t1", "t2")); struct timespec at2[2] = { { -40, 500000000 }, { 1LL << 32, 250000000 } }; T(utimensat(AT_FDCWD, "t2", at2, 0)); times("t1"); at2[0].tv_nsec = UTIME_OMIT; at2[1].tv_sec = 77; T(utimensat(AT_FDCWD, "t1", at2, 0)); times("t2");
	at2[0].tv_nsec = 0; at2[0].tv_sec = 1; at2[1].tv_nsec = UTIME_OMIT; T(utimensat(AT_FDCWD, "t1", at2, 0)); times("t2"); at2[0].tv_nsec = 1000000000; T(utimensat(AT_FDCWD, "t1", at2, 0)); T(rename("t2", "t3")); T(unlink("t1")); times("t3"); T(utimensat(AT_FDCWD, "t3", 0, 0)); stat("t3", &s); printf("now: %d\n", time(0) - s.st_mtime < 5 && time(0) - s.st_atime < 5); T(unlink("t3"));
	// A descriptor that cannot be.
	T(write((1 << 30) - 1, "x", 1)); T(read((1 << 30) - 1, l, 1)); T(fsync(999)); T(fchmod(999, 0600)); T(ftruncate(999, 1)); T(pwrite(999, "x", 1, 0)); f = open("ap", O_RDWR | O_CREAT | O_APPEND, 0600); struct iovec part = { "abc", 3 }; T(write(f, "12", 2)); T(pwritev2(f, &part, 1, -1, 0)); T(pwritev2(f, &part, 1, 0, RWF_APPEND | RWF_SYNC)); T(lseek(f, 0, SEEK_CUR)); T(preadv2(f, &(struct iovec){ l, 9 }, 1, 6, 0)); T(unlink("ap"));
	// Files may not become larger than the limit.
	// The output may be a file too, so nothing is printed meanwhile.
	struct rlimit most = { 10, RLIM_INFINITY }, all = { RLIM_INFINITY, RLIM_INFINITY }; long got[8], why[8]; int n = 0, heard[8]; signal(SIGXFSZ, caught); fflush(stdout); setrlimit(RLIMIT_FSIZE, &most); f = open("w", O_RDWR | O_CREAT, 0600);
#define Q(x) do { errno = 0; signals = 0; got[n] = (x); why[n] = got[n] < 0 ? errno : 0; heard[n++] = signals; } while (0)
	Q(write(f, "12345678", 8)); Q(write(f, "12345678", 8)); Q(write(f, "x", 1)); Q(pwrite(f, "x", 1, 3)); Q(ftruncate(f, 11)); Q(ftruncate(f, 10)); signal(SIGXFSZ, SIG_IGN); Q(pwrite(f, "x", 1, 20));
	setrlimit(RLIMIT_FSIZE, &all); for (int i = 0; i < n; i++) printf("limited %d: %ld %ld, %d signals\n", i, got[i], why[i], heard[i]); T(unlink("w"));
	return 0;
}
