/* Named pipes. Prints the same on Linux and in URE. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#define TRY(e) ({ errno = 0; long r_ = (e); printf("%s: %ld %d\n", #e, r_, r_ < 0 ? errno : 0); fflush(stdout); r_; })
#define OPENS(e) ({ errno = 0; int r_ = (e); printf("%s: %s %d\n", #e, r_ < 0 ? "no" : "yes", r_ < 0 ? errno : 0); fflush(stdout); r_; })
static void *writer(void *a) { usleep(100000); int f = open("p", O_WRONLY); if (write(f, "hello", 5) != 5) puts("?"); usleep(50000); if (write(f, " you", 4) != 4) puts("?"); close(f); return a; }
static void *reader(void *a) { usleep(100000); int f = open("p", O_RDONLY); char b[9] = {0}; ssize_t n = read(f, b, 8); usleep(50000); printf("the reader got %zd %s\n", n, b); fflush(stdout); close(f); return a; }
static int events(int f, int want) { struct pollfd p = {f, want, 0}; poll(&p, 1, 0); return p.revents; }

int main(void) {
  alarm(20); signal(SIGPIPE, SIG_IGN); struct stat s; char b[64]; pthread_t t; int r, w, n;
  TRY(mkfifo("p", 0640)); lstat("p", &s); printf("%o %lld\n", s.st_mode, (long long)s.st_size); TRY(mkfifo("p", 0600)); TRY(mkfifo("none/p", 0600)); TRY(mknod("q", S_IFIFO | 0600, 0)); TRY(open("p", O_CREAT | O_EXCL | O_RDWR, 0600)); TRY(mkdir("p", 0700)); TRY(rmdir("p")); TRY(chdir("p"));
  DIR *d = opendir("."); for (struct dirent *e; (e = readdir(d));) if (!strcmp(e->d_name, "p")) printf("listed %d\n", e->d_type == DT_FIFO); closedir(d);
  OPENS(open("p", O_WRONLY | O_NONBLOCK)); r = OPENS(open("p", O_RDONLY | O_NONBLOCK)); fstat(r, &s); printf("%o\n", s.st_mode); TRY(read(r, b, 9)); printf("%x\n", events(r, POLLIN)); w = OPENS(open("p", O_WRONLY | O_NONBLOCK)); TRY(read(r, b, 9)); TRY(write(w, "abc", 3)); printf("%x\n", events(r, POLLIN)); TRY(read(r, b, 9)); close(w); TRY(read(r, b, 9)); printf("%x\n", events(r, POLLIN));
  w = OPENS(open("p", O_WRONLY)); int w2 = OPENS(open("p", O_WRONLY)); TRY(write(w, "1", 1)); TRY(write(w2, "2", 1)); close(w); TRY(read(r, b, 9)); TRY(read(r, b, 9)); close(r); TRY(write(w2, "x", 1)); printf("%x\n", events(w2, POLLOUT)); close(w2); TRY(lseek(OPENS(open("p", O_RDWR)), 0, SEEK_SET));

  /* Opening waits for the other side. */
  close(6); for (int i = 3; i < 9; i++) close(i);
  pthread_create(&t, 0, writer, 0); r = OPENS(open("p", O_RDONLY)); while ((n = read(r, b, sizeof b)) > 0) { printf("%.*s|\n", n, b); } printf("the end: %d\n", n); close(r); pthread_join(t, 0);
  pthread_create(&t, 0, reader, 0); w = OPENS(open("p", O_WRONLY)); TRY(write(w, "to you", 6)); pthread_join(t, 0); close(w);

  /* Data does not outlive the last that has it open; both ends in one. */
  w = OPENS(open("p", O_RDWR)); TRY(write(w, "gone", 4)); close(w); r = OPENS(open("p", O_RDONLY | O_NONBLOCK)); TRY(read(r, b, 9)); close(r); w = OPENS(open("p", O_RDWR)); TRY(write(w, "self", 4)); TRY(read(w, b, 9));
  TRY(rename("p", "o")); r = OPENS(open("o", O_RDONLY)); TRY(write(w, "moved", 5)); TRY(read(r, b, 9)); TRY(unlink("o")); TRY(write(w, "still", 5)); TRY(read(r, b, 9)); TRY(mkfifo("o", 0600)); OPENS(open("o", O_WRONLY | O_NONBLOCK)); TRY(chmod("q", 0444)); OPENS(open("q", O_RDWR)); TRY(link("q", "q")); TRY(truncate("q", 3)); TRY(unlink("q")); TRY(unlink("o"));
  return 0;
}
