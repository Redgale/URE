// Packages of R include <unistd.h> inside a namespace: what it declares of URE may only use types that are the same everywhere.
#include <setjmp.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <stdio.h>
namespace inside {
#include <unistd.h>
int ends() { int status = 0; pid_t p = vfork(); if (!p) _exit(7); waitpid(p, &status, 0); return WEXITSTATUS(status); }
}
int main() { jmp_buf b; if (!setjmp(b)) longjmp(b, 1); printf("%d\n", inside::ends()); }
