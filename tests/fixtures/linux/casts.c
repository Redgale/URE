/* Functions called through pointers of another type, and declared differently elsewhere, as much C code does. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef void (*Each)(void *item, void *data);
static void each(void **l, Each f, void *data) { for (; *l; l++) f(*l, data); }
static void show(const char *s) { printf("item %s\n", s); }
static int count; static int counted(void *a, void *b) { (void)a; (void)b; return ++count; }
static void nothing(void) { puts("nothing"); }
static int compare(const char **a, const char **b) { return strcmp(*a, *b); }
static void *same(void *p) { return p; }
static void quiet(void *p) { printf("thread %s\n", (char *)p); }
int elsewhere();
int main(void)
{
	char *l[] = { "pear", "apple", "fig", NULL };
	qsort(l, 3, sizeof *l, (int (*)(const void *, const void *))compare);
	each((void **)l, (Each)show, NULL);
	each((void **)l, (Each)counted, l);
	each((void **)l + 2, (Each)nothing, l);
	printf("%d %s\n", count, (char *)((void *(*)(void *, int, int))same)(l[1], 2, 3));
	printf("%d\n", elsewhere(3, 4));
	pthread_t t; pthread_create(&t, NULL, (void *(*)(void *))quiet, "runs"); pthread_join(t, NULL);
	atexit(nothing);
	return 0;
}
int elsewhere(int a, int b) { return a * 10 + b; }
