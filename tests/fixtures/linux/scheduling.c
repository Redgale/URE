/* Policies of the scheduler: asked for, set, refused, and what children get. */
#define _GNU_SOURCE
#include <stdio.h>
#include <errno.h>
#include <sched.h>
#include <string.h>
#include <unistd.h>
#include <pthread.h>
#include <sys/wait.h>
#include <sys/syscall.h>
#include <sys/resource.h>
#define P(x) do { errno = 0; long r = (x); printf("%s = %ld %d\n", #x, r < 0 ? -1 : r, r < 0 ? errno : 0); } while (0)
#define N(call, ...) syscall(SYS_sched_##call, __VA_ARGS__)
struct attr { unsigned size, policy; unsigned long long flags; int nice; unsigned priority; unsigned long long runtime, deadline, period; };
static void *other(void *first) {
	struct sched_param q = { 5 }; int policy = 9; cpu_set_t set; long me = syscall(SYS_gettid);
	printf("other: %d ", pthread_getschedparam(pthread_self(), &policy, &q)); printf("%d %d\n", policy, q.sched_priority); policy = 9;
	printf("first: %d ", pthread_getschedparam(*(pthread_t *)first, &policy, &q)); printf("%d %d\n", policy, q.sched_priority);
	q.sched_priority = 0; printf("%d ", pthread_setschedparam(pthread_self(), SCHED_OTHER, &q)); q.sched_priority = 3; printf("%d %d\n", pthread_setschedparam(pthread_self(), SCHED_OTHER, &q), pthread_setschedparam(pthread_self(), SCHED_FIFO, &q));
	printf("%d\n", me != getpid()); P(N(getscheduler, me)); P(N(getaffinity, me, sizeof set, &set) > 0); errno = 0; P(getpriority(PRIO_PROCESS, me)); return 0;
}
int main(void) {
	pthread_t first = pthread_self(), o; pthread_create(&o, 0, other, &first); pthread_join(o, 0);
	int p[] = { 7 }, none[] = { 0 }, one[] = { 1 }, many[] = { 100 }, w; struct timespec t; struct attr a;
	P(N(getscheduler, 0)); P(N(getparam, 0, p)); printf("%d\n", p[0]); P(N(getparam, 0, 0)); P(N(getscheduler, -1)); P(N(getscheduler, 999999)); P(N(getparam, 999999, p));
	for (int i = -1; i < 9; i++) { printf("policy %d: ", i); P(N(get_priority_min, i)); P(N(get_priority_max, i)); }
	P(N(setscheduler, 0, 0, none)); P(N(setscheduler, 0, 0, one)); P(N(setscheduler, 0, 1, none)); P(N(setscheduler, 0, 2, many)); P(N(setscheduler, 0, 4, none)); P(N(setscheduler, 0, 99, none)); P(N(setscheduler, 0, -1, none)); P(N(setscheduler, 0, 0, 0)); P(N(setscheduler, 999999, 0, none)); P(N(setscheduler, -5, 0, none));
	P(N(setparam, 0, none)); P(N(setparam, 0, one)); P(N(setparam, 999999, none));
	P(N(setscheduler, 0, 3, none)); P(N(getscheduler, 0)); fflush(stdout);
	if (!fork()) { P(N(getscheduler, 0)); fflush(stdout); _exit(0); } wait(&w);
	memset(&a, 9, sizeof a); P(N(getattr, 0, &a, sizeof a, 0)); printf("%u %u %llu %d %u\n", a.size, a.policy, a.flags, a.nice, a.priority); P(N(getattr, 0, &a, 47, 0)); P(N(getattr, 0, &a, sizeof a, 1)); P(N(getattr, 999999, &a, sizeof a, 0));
	memset(&a, 0, sizeof a); a.size = sizeof a; a.nice = 3; P(N(setattr, 0, &a, 0)); P(getpriority(PRIO_PROCESS, 0)); P(N(getscheduler, 0)); P(N(setattr, 0, &a, 1)); a.policy = 77; P(N(setattr, 0, &a, 0));
	P(sched_rr_get_interval(0, &t)); printf("%d\n", t.tv_sec == 0 && t.tv_nsec >= 0); P(sched_rr_get_interval(999999, &t));
	P(N(setscheduler, 0, 0x40000003, none)); P(N(getscheduler, 0)); fflush(stdout); if (!fork()) { P(N(getscheduler, 0)); P(getpriority(PRIO_PROCESS, 0)); fflush(stdout); _exit(0); } wait(&w); P(N(setscheduler, 0, 3, none)); 
	P(N(setscheduler, 0, 5, none)); P(N(getscheduler, 0)); P(N(setscheduler, 0, 0, none)); P(N(getscheduler, 0));
	P(N(setscheduler, 0, 0x40000005, none)); P(N(getscheduler, 0)); P(N(setscheduler, 0, 0x40000005, none)); P(N(setscheduler, 0, 0x40000000, none)); P(N(getscheduler, 0));
	return 0;
}
