/* Memory shared by name, folders that every Linux has, and what /proc says of memory and sockets. */
#include <arpa/inet.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
static int has(const char *file, const char *text) { char l[512]; int n = 0; FILE *f = fopen(file, "r"); if (!f) return -1; while (fgets(l, sizeof l, f)) n += strstr(l, text) != NULL; fclose(f); return n; }
static int inside(void *p) { char l[512]; int n = 0; FILE *f = fopen("/proc/self/maps", "r"); if (!f) return -1; while (fgets(l, sizeof l, f)) { unsigned long a, b; char m[5]; if (sscanf(l, "%lx-%lx %4s", &a, &b, m) == 3 && (unsigned long)p >= a && (unsigned long)p < b) n += m[0] == 'r' && m[1] == 'w'; } fclose(f); return n; }
static char global[64] = "g";
int main(void)
{
	char name[64], path[96], text[64]; struct stat s;
	snprintf(name, sizeof name, "/ure-fixture-%d", getpid());
	int f = shm_open(name, O_RDWR | O_CREAT | O_EXCL, 0600);
	int r = ftruncate(f, 4096), again = shm_open(name, O_RDWR | O_CREAT | O_EXCL, 0600); printf("shm %d %d %d\n", f >= 0, r, again);
	printf("write %zd\n", pwrite(f, "shared", 6, 0));
	char *m = mmap(NULL, 4096, PROT_READ, MAP_SHARED, f, 0); printf("map %.6s\n", m);
	snprintf(path, sizeof path, "/dev/shm%s", name); r = stat(path, &s); printf("file %d %lld %o\n", r, (long long)s.st_size, s.st_mode & 0777);
	r = shm_unlink(name); again = shm_unlink(name); printf("unlink %d %d %d\n", r, again, access(path, F_OK));
	for (const char *const *d = (const char *const[]){ "/tmp", "/var/tmp", "/dev/shm", NULL }; *d; d++) printf("%s %d %d\n", *d, stat(*d, &s) == 0 && S_ISDIR(s.st_mode), access(*d, W_OK));
	int local; printf("maps %d %d\n", inside(global), inside(&local));
	int t = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in a = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) }; socklen_t n = sizeof a;
	bind(t, (void *)&a, n); listen(t, 1); getsockname(t, (void *)&a, &n); fstat(t, &s);
	snprintf(text, sizeof text, " 0100007F:%04X 00000000:0000 0A ", ntohs(a.sin_port)); printf("tcp %d", has("/proc/net/tcp", text));
	snprintf(text, sizeof text, " %llu ", (unsigned long long)s.st_ino); printf(" %d\n", has("/proc/net/tcp", text));
	struct sockaddr_un u = { AF_UNIX }; snprintf(u.sun_path, sizeof u.sun_path, "/tmp%s", name); int l = socket(AF_UNIX, SOCK_STREAM, 0); bind(l, (void *)&u, sizeof u); listen(l, 1); fstat(l, &s);
	snprintf(text, sizeof text, " 0001 01 %llu %s\n", (unsigned long long)s.st_ino, u.sun_path); printf("unix %d\n", has("/proc/net/unix", text)); unlink(u.sun_path);
	printf("heads %d %d %d\n", has("/proc/net/dev", "Receive"), has("/proc/net/route", "Iface"), has("/proc/net/udp", "local_address"));
}
