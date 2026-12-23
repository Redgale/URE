// Threads: run by tests/browser/toolchain.test.mjs in URE and on this machine.
#define _GNU_SOURCE
#include <errno.h>
#include <stdatomic.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <threads.h>
#include <time.h>
#include <unistd.h>
#define IS(x) do { if (!(x)) { printf("line %d: %s (errno %d)\n", __LINE__, #x, errno); exit(1); } } while (0)
static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t full = PTHREAD_COND_INITIALIZER, empty = PTHREAD_COND_INITIALIZER;
static int queue[4], n, sum, onces; static atomic_int freed; static _Thread_local int own = 7; static _Thread_local char text[20]; static pthread_key_t key; static pthread_once_t once = PTHREAD_ONCE_INIT;
static void *produce(void *a) { for (int i = 1; i <= 1000; i++) { pthread_mutex_lock(&m); while (n == 4) pthread_cond_wait(&full, &m); queue[n++] = i; pthread_cond_signal(&empty); pthread_mutex_unlock(&m); } return a; }
static void *consume(void *a) { for (int i = 0; i < 1000; i++) { pthread_mutex_lock(&m); while (!n) pthread_cond_wait(&empty, &m); sum += queue[--n]; pthread_cond_signal(&full); pthread_mutex_unlock(&m); } return a; }
static int deep(int k) { volatile char b[500]; b[0] = k; if (!k) { usleep(1000); return 0; } return deep(k - 1) + (b[0] == (char)k); }
static void release(void *v) { freed += *(int *)v; free(v); }
static void first(void) { onces++; usleep(2000); }
static void *each(void *a) { int id = (int)(size_t)a; pthread_once(&once, first); IS(onces == 1); IS(own == 7); own = id; snprintf(text, 20, "thread %d", id); int *v = malloc(4); *v = id; pthread_setspecific(key, v); errno = id;
  IS(deep(100 * id) == 100 * id); IS(own == id && errno == id); char s[20]; snprintf(s, 20, "thread %d", id); IS(!strcmp(s, text)); IS(pthread_getspecific(key) == v); if (id == 3) pthread_exit((void *)33); return (void *)(size_t)(id * 2); }
static int c11(void *a) { thrd_sleep(&(struct timespec){.tv_nsec = 5000000}, 0); *(int *)a = 5; return 9; }
static sem_t s; static void *poster(void *a) { for (int i = 0; i < 3; i++) { usleep(3000); sem_post(&s); } return 0; }
static void cleanup(void *a) { (*(int *)a)++; }
static void *leaves(void *a) { pthread_cleanup_push(cleanup, a); pthread_cleanup_push(cleanup, a); pthread_cleanup_pop(1); pthread_exit(0); pthread_cleanup_pop(0); }
static int rounds[3], serial; static pthread_barrier_t gate; static pthread_rwlock_t many = PTHREAD_RWLOCK_INITIALIZER; static atomic_int readers, most; static int writing;
static void *meets(void *a) { for (int i = 0; i < 3; i++) { usleep(1000 * (size_t)a); rounds[i]++; if (pthread_barrier_wait(&gate) == PTHREAD_BARRIER_SERIAL_THREAD) serial++; IS(rounds[i] == 3); } return 0; }
static void *reads(void *a) { for (int i = 0; i < 5; i++) { pthread_rwlock_rdlock(&many); IS(!writing); if (++readers > most) most = readers; usleep(2000); readers--; pthread_rwlock_unlock(&many); usleep(3000); } return a; }
static void *writes(void *a) { for (int i = 0; i < 5; i++) { pthread_rwlock_wrlock(&many); IS(!readers && !writing); writing = 1; usleep(1000); writing = 0; pthread_rwlock_unlock(&many); usleep(1000); } return a; }
static volatile sig_atomic_t alarms; static void on_alarm(int n) { (void)n; alarms++; }
static void *sleeps(void *a) { usleep(60000); return a; }
static int ends[2]; static void *reader(void *a) { char b[20]; ssize_t k = read(ends[0], b, 20); IS(k == 5 && !memcmp(b, "piped", 5)); return a; }
static void *child(void *a) { int s = system("exit 7"); IS(WIFEXITED(s) && WEXITSTATUS(s) == 7); return a; }
static void *prints(void *a) { for (int i = 0; i < 200; i++) printf("%c%c%c%c\n", (char)(size_t)a, (char)(size_t)a, (char)(size_t)a, (char)(size_t)a); return 0; }
static void *noisy(void *on) { while (*(atomic_int *)on) { kill(getpid(), SIGUSR1); usleep(2000); } return 0; }
static void *greedy(void *end) { time_t from = time(0); while (!*(atomic_int *)end && time(0) - from < 3) { pthread_mutex_lock(&m); for (volatile int i = 0; i < 100000; i++) {} pthread_mutex_unlock(&m); } return time(0) - from < 2 ? 0 : end; }
/* Signals a condition as soon as it gets the lock, which the waiter lets go of on starting to wait, after a long turn. */
static pthread_mutex_t at_once = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t told = PTHREAD_COND_INITIALIZER; static int said;
static void *tells(void *a) { pthread_mutex_lock(&at_once); said = 1; pthread_cond_signal(&told); pthread_mutex_unlock(&at_once); return a; }
static void alarm_soon(void) { struct itimerval soon = {.it_value.tv_usec = 20000}; IS(!setitimer(ITIMER_REAL, &soon, 0)); }
int main(void) {
  pthread_t t[9]; void *r; own = 1; IS(!pthread_key_create(&key, release));
  pthread_mutex_lock(&at_once); IS(!pthread_create(t, 0, tells, 0)); usleep(2000); for (volatile int i = 0; i < 20000000; i++) {}
  while (!said) pthread_cond_wait(&told, &at_once); pthread_mutex_unlock(&at_once); IS(!pthread_join(t[0], 0));
  IS(!pthread_create(t, 0, produce, (void *)5)); IS(!pthread_create(t + 1, 0, consume, 0)); IS(!pthread_join(t[0], &r) && r == (void *)5); IS(!pthread_join(t[1], 0)); IS(sum == 500500);
  for (size_t i = 0; i < 9; i++) IS(!pthread_create(t + i, 0, each, (void *)i)); for (size_t i = 0; i < 9; i++) { IS(!pthread_join(t[i], &r)); IS(r == (void *)(i == 3 ? 33 : i * 2)); } IS(own == 1 && !*text && freed == 36);
  struct timespec at; clock_gettime(CLOCK_REALTIME, &at); at.tv_nsec += 20000000; if (at.tv_nsec > 999999999) at.tv_sec++, at.tv_nsec -= 1000000000; pthread_mutex_lock(&m); IS(pthread_cond_timedwait(&full, &m, &at) == ETIMEDOUT); IS(pthread_mutex_trylock(&m) == EBUSY); pthread_mutex_unlock(&m);
  int five = 0, code; thrd_t c; IS(thrd_create(&c, c11, &five) == thrd_success); IS(thrd_join(c, &code) == thrd_success && code == 9 && five == 5);
  IS(!sem_init(&s, 0, 0)); IS(sem_trywait(&s) < 0 && errno == EAGAIN); IS(sem_timedwait(&s, &at) < 0 && errno == ETIMEDOUT); pthread_create(t, 0, poster, 0); for (int i = 0; i < 3; i++) IS(!sem_wait(&s)); pthread_join(t[0], 0);
  // Attributes read back what was set, the clock of a condition among them.
  { pthread_attr_t ta; size_t n; int d, ty; clockid_t ck; pthread_condattr_t ca; pthread_mutexattr_t ma; pthread_attr_init(&ta); pthread_attr_setstacksize(&ta, 1 << 18); pthread_attr_setdetachstate(&ta, PTHREAD_CREATE_DETACHED);
    pthread_condattr_init(&ca); pthread_condattr_setclock(&ca, CLOCK_MONOTONIC); pthread_mutexattr_init(&ma); pthread_mutexattr_settype(&ma, PTHREAD_MUTEX_ERRORCHECK);
    IS(!pthread_attr_getstacksize(&ta, &n) && n == 1 << 18 && !pthread_attr_getdetachstate(&ta, &d) && d == PTHREAD_CREATE_DETACHED && !pthread_condattr_getclock(&ca, &ck) && ck == CLOCK_MONOTONIC && !pthread_mutexattr_gettype(&ma, &ty) && ty == PTHREAD_MUTEX_ERRORCHECK); }
  int cleaned = 0; pthread_create(t, 0, leaves, &cleaned); pthread_join(t[0], 0); IS(cleaned == 2);
  pthread_mutexattr_t a; pthread_mutex_t k; pthread_mutexattr_init(&a); pthread_mutexattr_settype(&a, PTHREAD_MUTEX_RECURSIVE); pthread_mutex_init(&k, &a); IS(!pthread_mutex_lock(&k) && !pthread_mutex_trylock(&k) && !pthread_mutex_unlock(&k) && !pthread_mutex_unlock(&k) && pthread_mutex_unlock(&k) == EPERM);
  pthread_mutexattr_settype(&a, PTHREAD_MUTEX_ERRORCHECK); pthread_mutex_init(&k, &a); IS(!pthread_mutex_lock(&k) && pthread_mutex_lock(&k) == EDEADLK && !pthread_mutex_unlock(&k) && pthread_mutex_unlock(&k) == EPERM);
  pthread_barrier_init(&gate, 0, 3); for (size_t i = 0; i < 3; i++) pthread_create(t + i, 0, meets, (void *)i); for (int i = 0; i < 3; i++) pthread_join(t[i], 0); IS(serial == 3);
  for (int i = 0; i < 5; i++) pthread_create(t + i, 0, i < 3 ? reads : writes, 0); for (int i = 0; i < 5; i++) pthread_join(t[i], 0); IS(most > 1);
  /* A key is empty when it is given out again. */
  pthread_key_t one, two; IS(!pthread_key_create(&one, 0)); pthread_setspecific(one, &n); pthread_key_delete(one); IS(!pthread_key_create(&two, 0) && !pthread_getspecific(two));
  /* A signal interrupts sem_wait in the first thread, but not waiting for a thread. */
  signal(SIGALRM, on_alarm); siginterrupt(SIGALRM, 1); IS(!pthread_create(t, 0, sleeps, &n)); sigset_t set; sigemptyset(&set); alarm_soon(); IS(sem_wait(&s) < 0 && errno == EINTR && alarms == 1); alarm_soon(); IS(!pthread_join(t[0], &r) && r == &n && alarms == 2);
  /* Signals do not end or lengthen the wait for a condition, however many come. */
  signal(SIGUSR1, on_alarm); atomic_int noise = 1; IS(!pthread_create(t, 0, noisy, &noise)); clock_gettime(CLOCK_REALTIME, &at); at.tv_nsec += 50000000; if (at.tv_nsec > 999999999) at.tv_sec++, at.tv_nsec -= 1000000000; pthread_mutex_lock(&m); IS(pthread_cond_timedwait(&full, &m, &at) == ETIMEDOUT); pthread_mutex_unlock(&m); noise = 0; pthread_join(t[0], 0); IS(alarms > 3);
  /* A thread that always holds the lock, but for a moment, leaves that moment to others (Linux does not promise that). Invalid times are refused. */
  IS(!pthread_create(t, 0, greedy, &noise)); usleep(5000); pthread_mutex_lock(&m); noise = 1; at.tv_nsec = -1; IS(pthread_mutex_timedlock(&m, &at) == EINVAL); pthread_mutex_unlock(&m); pthread_join(t[0], &r);
#ifdef __wasm__
  IS(!r);
#endif
  /* While one thread waits for input or a program, others go on. */
  IS(!pipe(ends)); pthread_create(t, 0, reader, 0); pthread_create(t + 1, 0, child, 0); usleep(5000); IS(write(ends[1], "piped", 5) == 5); pthread_join(t[0], 0); pthread_join(t[1], 0);
  /* Lines of the same stream stay whole. */
  fflush(stdout); for (size_t i = 0; i < 3; i++) pthread_create(t + i, 0, prints, (void *)('a' + i)); for (int i = 0; i < 3; i++) pthread_join(t[i], 0);
  IS(!pthread_create(t, 0, sleeps, &n) && !pthread_detach(t[0])); IS(pthread_join(t[0], 0) == EINVAL);
  puts("all right"); return 0;
}
