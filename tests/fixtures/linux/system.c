// What the system says of itself. The numbers differ from computer to computer, so this compares the answers with each other.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/statfs.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/sysinfo.h>
#include <sys/times.h>
#include <sys/utsname.h>
#include <sys/prctl.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) printf("%s: %s\n", #x, (x) ? "yes" : "no")
static char text[1 << 20];
static char *file(const char *path)
{
	int f = open(path, O_RDONLY); ssize_t n = 0, r;
	while (f >= 0 && (r = read(f, text + n, sizeof text - 1 - n)) > 0) n += r;
	if (f >= 0) close(f);
	text[n] = 0; return text;
}
static long long field(const char *name) { char *at = strstr(file("/proc/meminfo"), name); return at ? atoll(at + strlen(name) + 1) : -1; }
static int count(const char *s, const char *of) { int n = 0; while ((s = strstr(s, of))) { n++; s++; } return n; }
static void compute(int ms) { struct timespec a, b; volatile double x = 1; (void)x; clock_gettime(CLOCK_MONOTONIC, &a); do { for (int i = 0; i < 10000; i++) x = x * 1.0000001; clock_gettime(CLOCK_MONOTONIC, &b); } while ((b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000 < ms); }
static double cpu(int who) { struct rusage r; getrusage(who, &r); return r.ru_utime.tv_sec * 1e3 + r.ru_utime.tv_usec / 1e3 + r.ru_stime.tv_sec * 1e3 + r.ru_stime.tv_usec / 1e3; }

int main(int argc, char **argv)
{
	struct utsname u; struct sysinfo s; struct statvfs v; struct statfs f; char at[4096], link[64]; ssize_t n;
	if (argc > 1) { compute(120); return 0; }

	uname(&u); file("/proc/sys/kernel/osrelease"); text[strcspn(text, "\n")] = 0; CHECK(!strcmp(text, u.release));
	file("/proc/sys/kernel/hostname"); text[strcspn(text, "\n")] = 0; CHECK(!strcmp(text, u.nodename));
	snprintf(at, sizeof at, "Linux version %s ", u.release); CHECK(!strncmp(file("/proc/version"), at, strlen(at)));
	CHECK(strstr(file("/etc/os-release"), "\nID=") || !strncmp(text, "ID=", 3)); CHECK(strstr(text, "PRETTY_NAME="));

	long cpus = sysconf(_SC_NPROCESSORS_ONLN); cpu_set_t set; CHECK(cpus >= 1);
	CHECK(sched_getaffinity(0, sizeof set, &set) == 0 && CPU_COUNT(&set) == cpus);
	CHECK(count(file("/proc/cpuinfo"), "processor\t:") == cpus); CHECK(strstr(text, "model name\t: "));
	CHECK(count(file("/proc/stat"), "\ncpu") == cpus); CHECK(strstr(text, "\nbtime "));

	CHECK(sysinfo(&s) == 0); double all = (double)s.totalram * s.mem_unit;
	CHECK(all > 0 && s.freeram <= s.totalram && s.procs > 0);
	CHECK(all / 1024 == field("MemTotal:")); CHECK((double)sysconf(_SC_PHYS_PAGES) * sysconf(_SC_PAGESIZE) == all);
	CHECK(field("MemAvailable:") > 0 && field("MemFree:") <= field("MemTotal:")); CHECK(field("SwapTotal:") >= 0);
	double up = atof(file("/proc/uptime")); CHECK(up - s.uptime < 3 && s.uptime - up < 3);
	double l[3]; CHECK(getloadavg(l, 3) == 3); int running, there; CHECK(sscanf(file("/proc/loadavg"), "%*f %*f %*f %d/%d", &running, &there) == 2 && running >= 1 && there >= running);

	CHECK(statvfs("/", &v) == 0 && v.f_blocks > 0 && v.f_bfree <= v.f_blocks && v.f_frsize > 0 && v.f_namemax == 255);
	CHECK(statfs("/proc", &f) == 0 && f.f_type == 0x9fa0); int d = open(".", O_RDONLY); CHECK(fstatfs(d, &f) == 0 && f.f_blocks > 0);
	errno = 0; CHECK(statvfs("/not/there", &v) == -1 && errno == ENOENT);

	n = readlink("/proc/self/exe", at, sizeof at - 1); at[n > 0 ? n : 0] = 0; CHECK(n > 0 && at[0] == '/' && !strcmp(strrchr(at, '/'), strrchr(argv[0], '/')));
	CHECK(access("/proc/self/exe", X_OK) == 0); FILE *self = fopen("/proc/self/exe", "rb"); CHECK(self != 0); if (self) fclose(self);
	char cwd[4096]; getcwd(cwd, sizeof cwd); n = readlink("/proc/self/cwd", at, sizeof at - 1); at[n > 0 ? n : 0] = 0; CHECK(!strcmp(at, cwd));
	snprintf(link, sizeof link, "/proc/%d/exe", getppid()); CHECK(readlink(link, at, sizeof at) > 0);
	char *path = getenv("PATH"); file("/proc/self/environ"); int same = 0; for (char *e = text; *e; e += strlen(e) + 1) if (!strncmp(e, "PATH=", 5)) same = !strcmp(e + 5, path); CHECK(same);
	DIR *dir = opendir("/sys/devices/system/cpu"); int dirs = 0; for (struct dirent *e; dir && (e = readdir(dir));) { int i, end; if (sscanf(e->d_name, "cpu%d%n", &i, &end) == 1 && !e->d_name[end]) dirs++; } CHECK(dirs >= cpus);

	char name[17] = {0}; CHECK(prctl(PR_SET_NAME, "a name that is long") == 0 && prctl(PR_GET_NAME, name) == 0 && !strcmp(name, "a name that is ")); CHECK(!strcmp(file("/proc/self/comm"), "a name that is \n"));
	/* Linux shows what is there now where the arguments were. */
	char was = argv[0][0]; argv[0][0] = '#'; prctl(PR_SET_NAME, name); CHECK(file("/proc/self/cmdline")[0] == '#' && !strcmp(text, argv[0])); argv[0][0] = was; prctl(PR_SET_NAME, name); CHECK(!strcmp(file("/proc/self/cmdline"), argv[0]));
	snprintf(at, sizeof at, "PPid:\t%d\n", getppid()); CHECK(strstr(file("/proc/self/status"), at) && strstr(text, "Name:\ta name that is \n")); CHECK(prctl(PR_GET_DUMPABLE) >= 0); errno = 0; CHECK(prctl(9999) == -1 && errno == EINVAL);

	// Time that a program computes, and time that it waits.
	clock_t c = clock(); compute(100); double ms = (clock() - c) * 1000.0 / CLOCKS_PER_SEC; CHECK(ms > 50 && ms < 1000);
	double before = cpu(RUSAGE_SELF); CHECK(before > 50); usleep(200000); CHECK(cpu(RUSAGE_SELF) - before < 100);
	CHECK(cpu(RUSAGE_CHILDREN) == 0); fflush(stdout);
	if (!vfork()) { execl("/proc/self/exe", argv[0], "compute", (char *)0); _exit(1); }
	int st; wait(&st); CHECK(st == 0); CHECK(cpu(RUSAGE_CHILDREN) > 50);
	struct tms t; CHECK(times(&t) != (clock_t)-1 && t.tms_utime + t.tms_stime >= 5 && t.tms_cutime + t.tms_cstime >= 5);
	/* A program may keep to some of the processors. Its children do too. */
	cpu_set_t one, got; int first = 0; while (!CPU_ISSET(first, &set)) first++; CPU_ZERO(&one); CPU_SET(first, &one);
	CHECK(sched_setaffinity(0, sizeof one, &one) == 0 && sched_getaffinity(0, sizeof got, &got) == 0 && CPU_EQUAL(&one, &got)); CHECK(sysconf(_SC_NPROCESSORS_ONLN) == cpus || sysconf(_SC_NPROCESSORS_ONLN) == 1);
	fflush(stdout); if (!fork()) _exit(sched_getaffinity(0, sizeof got, &got) || !CPU_EQUAL(&one, &got));
	CHECK(wait(&st) > 0 && st == 0);
	CPU_ZERO(&got); errno = 0; CHECK(sched_setaffinity(0, sizeof got, &got) == -1 && errno == EINVAL); errno = 0; CHECK(sched_setaffinity(999999, sizeof one, &one) == -1 && errno == ESRCH); CHECK(sched_setaffinity(0, sizeof set, &set) == 0);
	/* Only what a program with one thread has for itself anyway. */
	CHECK(unshare(0) == 0 && unshare(CLONE_FS | CLONE_FILES) == 0); errno = 0; CHECK(unshare(0x1) == -1 && errno == EINVAL); errno = 0; CHECK(unshare(CLONE_NEWNS) == -1 && errno == EPERM);
	int sig = -1; errno = 0; CHECK(prctl(PR_SET_PDEATHSIG, 99) == -1 && errno == EINVAL); CHECK(prctl(PR_SET_PDEATHSIG, SIGUSR1) == 0 && prctl(PR_GET_PDEATHSIG, &sig) == 0 && sig == SIGUSR1);
	/* `/proc/self` is the folder of the one who asks. */
	{ struct stat me, other, again;  CHECK(!stat("/proc/self", &me) && me.st_ino && !stat("/proc/self", &again) && again.st_ino == me.st_ino && !stat("/proc", &other) && other.st_ino != me.st_ino);
	snprintf(at, sizeof at, "/proc/%d", (int)getpid()); CHECK(!stat(at, &again) && again.st_ino == me.st_ino);
	int folder = open("/proc/self", O_RDONLY | O_DIRECTORY); CHECK(!fstat(folder, &again) && again.st_ino == me.st_ino); close(folder); }
	return 0;
}
