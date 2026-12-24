/* A library for children.c. Compiled twice: NUMBER tells the two apart. */
#include <stdio.h>
#include <stdlib.h>
extern int of_program(int);
int count = NUMBER, cleared[1000];
_Thread_local int mine = NUMBER + 5;
static const char *names[] = {"first", "second"};
static int twice(int a) { return 2 * a; }
static int (*volatile function)(int) = twice;
__attribute__((constructor)) static void begins(void) { count++; cleared[999] = 7; printf("library %d begins\n", NUMBER); }
int next(void) { cleared[0]++; mine++; return ++count; }
void tell(const char *who) { printf("%s: %d %d %d %d %s %d %d\n", who, count, cleared[0], cleared[999], mine, names[count % 2], function(count), of_program(count)); fflush(stdout); }
int calls(int (*f)(void)) { int before = count; int r = f(); return r + (count - before); }
