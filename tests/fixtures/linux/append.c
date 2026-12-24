// Where a file is that is opened for appending. Prints the same on Linux and in URE.
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <unistd.h>

static void see(const char *what, FILE *f) {
  long first = ftell(f); off_t of = lseek(fileno(f), 0, SEEK_CUR); fputs("xy", f); long then = ftell(f); fflush(f);
  printf("%s: %ld (%ld), then %ld, %ld (%ld)\n", what, first, (long)of, then, ftell(f), (long)lseek(fileno(f), 0, SEEK_CUR)); fclose(f);
}
static void fresh(void) { FILE *f = fopen("append.tmp", "w"); fputs("12345", f); fclose(f); }
int main(void) {
  fresh(); see("a", fopen("append.tmp", "a")); see("a again", fopen("append.tmp", "ae"));
  fresh(); FILE *f = fopen("append.tmp", "a+"); printf("a+ begins with %c\n", fgetc(f)); fclose(f); see("a+", fopen("append.tmp", "a+"));
  fresh(); see("fdopen a", fdopen(open("append.tmp", O_WRONLY), "a"));
  fresh(); see("fdopen a, O_APPEND", fdopen(open("append.tmp", O_WRONLY | O_APPEND), "a"));
  fresh(); see("fdopen a+", fdopen(open("append.tmp", O_RDWR), "a+"));
  fresh(); see("freopen a", freopen("append.tmp", "a", fopen("append.tmp", "r")));
  fresh(); see("w", fopen("append.tmp", "w")); fresh(); see("r+", fopen("append.tmp", "r+"));
  int p[2]; if (pipe(p)) return 1; f = fdopen(p[1], "a"); printf("a pipe: %ld\n", ftell(f)); fputs("z", f); fclose(f); char c; printf("%zd\n", read(p[0], &c, 1));
  unlink("append.tmp"); return 0;
}
