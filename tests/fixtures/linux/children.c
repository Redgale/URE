/* Children have the libraries that their parent loaded, as they were. */
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
int of_program(int a) { return a + 1000; }
static void *open_library(const char *name) { void *h = dlopen(name, RTLD_NOW); if (!h) { puts(dlerror()); exit(1); } return h; }
static void ends(pid_t p) { int s; fflush(stdout); waitpid(p, &s, 0); printf("ended %d %d\n", WIFEXITED(s) ? WEXITSTATUS(s) : -1, WIFSIGNALED(s) ? WTERMSIG(s) : 0); fflush(stdout); }
/* Called by the library: its child starts another program, as those of system() and popen() do. */
static int starts(void) { fflush(stdout); pid_t p = fork(); if (!p) { execlp("echo", "echo", "another program", (char *)0); _exit(9); } ends(p); return 4; }
static void *h;
static void *thread(void *a) {
  int (*next)(void) = dlsym(h, "next"); void (*tell)(const char *) = dlsym(h, "tell"); next(); tell("thread");
  pid_t p = fork(); if (!p) { next(); tell("child of the thread"); exit(3); } ends(p); tell("thread again"); return a;
}
int main(void) {
  h = open_library("./one.so");
  int (*next)(void) = dlsym(h, "next"); void (*tell)(const char *) = dlsym(h, "tell"); int *count = dlsym(h, "count");
  next(); tell("parent"); fflush(stdout);
  pid_t p = fork();
  if (!p) {
    next(); (*count) += 10; tell("child");
    printf("same places: %d %d\n", dlsym(h, "next") == (void *)next, dlsym(h, "count") == (void *)count);
    void *k = open_library("./two.so"); int (*other)(void) = dlsym(k, "next"); void (*tell_other)(const char *) = dlsym(k, "tell"); other(); tell_other("child, second library"); fflush(stdout);
    pid_t q = fork();
    if (!q) { next(); other(); tell("grandchild"); tell_other("grandchild, second library"); exit(5); }
    ends(q); tell("child again"); exit(4);
  }
  ends(p); tell("parent again");
  void *k = open_library("./two.so"); void (*tell_other)(const char *) = dlsym(k, "tell"); tell_other("parent, second library");
  int (*calls)(int (*)(void)) = dlsym(h, "calls"); printf("calls %d\n", calls(starts)); fflush(stdout);
  pthread_t t; pthread_create(&t, 0, thread, 0); pthread_join(t, 0); tell("parent at the end");
  return 0;
}
