// The clocks of single threads. Prints the same on Linux and in URE.
#define _GNU_SOURCE
#include <pthread.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>

static double at(clockid_t c) { struct timespec t; if (clock_gettime(c, &t)) return -1; return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static pthread_barrier_t done, go;
static double slept;
static void *computes(void *p) { volatile unsigned x = 0; (void)x; while (at(CLOCK_THREAD_CPUTIME_ID) < 200) for (int i = 0; i < 10000; i++) x += i; pthread_barrier_wait(&done); pthread_barrier_wait(&go); return p; }
static void *sleeps(void *p) { usleep(300000); slept = at(CLOCK_THREAD_CPUTIME_ID); pthread_barrier_wait(&done); pthread_barrier_wait(&go); return p; }

int main(void) {
  pthread_t a, b; clockid_t of_a, of_b, mine, process;
  double before = at(CLOCK_THREAD_CPUTIME_ID), whole = at(CLOCK_PROCESS_CPUTIME_ID);
  pthread_barrier_init(&done, 0, 3); pthread_barrier_init(&go, 0, 3);
  pthread_create(&a, 0, computes, 0); pthread_create(&b, 0, sleeps, 0);
  pthread_barrier_wait(&done);
  double after = at(CLOCK_THREAD_CPUTIME_ID);
  printf("the first thread waited: %d\n", before >= 0 && after - before < 100);
  printf("one slept: %d\n", slept >= 0 && slept < 100);
  printf("clocks: %d %d %d\n", pthread_getcpuclockid(a, &of_a), pthread_getcpuclockid(b, &of_b), pthread_getcpuclockid(pthread_self(), &mine));
  double ta = at(of_a), tb = at(of_b);
  printf("seen from outside: %d %d %d\n", ta >= 200 && ta < 2000, tb >= 0 && tb < 100, at(mine) >= after);
  printf("the process: %d %d\n", clock_getcpuclockid(0, &process), at(process) - whole >= 190);
  struct timespec r; printf("resolution: %d %d\n", clock_getres(of_a, &r), clock_getres(CLOCK_THREAD_CPUTIME_ID, &r));
  pthread_barrier_wait(&go); pthread_join(a, 0); pthread_join(b, 0);
  return 0;
}
