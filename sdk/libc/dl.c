/* Loading shared libraries. The linking itself is in crates/runtime/src/dl.js. */
#include "ure.h"
#include <dlfcn.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <wasi/api.h>

IMPORT("dl_error") int ure_dl_error(char *to, size_t size);
IMPORT("dl_open") int ure_dl_open(const void *file, size_t n, int size_alignment_needed[3]);
IMPORT("dl_needed") int ure_dl_needed(int lib, int i, char *to, size_t size);
IMPORT("dl_needs") void ure_dl_needs(int lib, int other);
/* What dl_link says of a library: two functions to call, or 0, and where its thread-local variables are, with their size, or 0. */
struct linked { void (*relocate)(void), (*construct)(void); char *tls; size_t tls_size; };
IMPORT("dl_link") int ure_dl_link(int lib, void *base, int global, struct linked *out);
/* The library's thread-local variables are the thread's own (threads.c) from now on. */
IMPORT("dl_tls") void ure_dl_tls(int lib, int number);
int __ure_library_tls(const char *at, size_t size, size_t align);
IMPORT("dl_global") void ure_dl_global(int lib);
IMPORT("dl_sym") intptr_t ure_dl_sym(int lib, const char *name, size_t n);

struct library { struct library *next; int number; char *base; size_t size; char path[]; };
static struct library *loaded, program;
static char message[1024], told[1024];
static int failed;
/* The reason is the last one the loader had, if none is given. */
static void *fail(const char *what, const char *why) {
  char reason[800];
  if (!why) { ure_dl_error(reason, sizeof reason); why = reason; }
  snprintf(message, sizeof message, "%s: %s", what, why);
  failed = 1;
  return NULL;
}
char *dlerror(void) { if (!failed) return NULL; failed = 0; return strcpy(told, message); }

/* These are part of every program built with -rdynamic. */
static int in_program(const char *name) {
  static const char *const names[] = {"libc.so", "libm.so", "libdl.so", "libpthread.so", "librt.so", "libutil.so", "libsetjmp.so", "libwasi-emulated-", "libpython", NULL};
  for (const char *const *n = names; *n; n++) if (!strncmp(name, *n, strlen(*n))) return 1;
  return 0;
}
static struct library *load(const char *asked, const char *path, int flags);
/* Beside the library that needs it, in LD_LIBRARY_PATH, or where libraries are installed. */
static struct library *search(const char *name, const char *beside, int flags) {
  const char *places[] = {beside, getenv("LD_LIBRARY_PATH"), "/usr/lib:/usr/local/lib"};
  char path[4096];
  for (int i = 0; i < 3; i++) for (const char *p = places[i]; p && *p;) {
    size_t n = strcspn(p, ":");
    if (n && snprintf(path, sizeof path, "%.*s/%s", (int)n, p, name) < (int)sizeof path && access(path, R_OK) == 0) return load(name, path, flags);
    p += n + (p[n] == ':');
  }
  return fail(name, "cannot open shared object file: No such file or directory");
}
static struct library *load(const char *asked, const char *path, int flags) {
  struct library *l;
  char *full = realpath(path, NULL), *file = NULL;
  struct stat s;
  int fd = full ? open(full, O_RDONLY | O_CLOEXEC) : -1, info[3];
  if (fd < 0 || fstat(fd, &s) < 0) { fail(asked, strerror(errno)); if (fd >= 0) close(fd); free(full); return NULL; }
  for (l = loaded; l; l = l->next) if (!strcmp(l->path, full)) { if (flags & RTLD_GLOBAL) ure_dl_global(l->number); close(fd); free(full); return l; }
  if (flags & RTLD_NOLOAD) { close(fd); free(full); return NULL; }
  size_t have = 0;
  if ((file = malloc(s.st_size + 1))) for (ssize_t n; have < (size_t)s.st_size && (n = read(fd, file + have, s.st_size - have)) > 0;) have += n;
  close(fd);
  int number = file ? ure_dl_open(file, have, info) : -1;
  free(file);
  l = number > 0 ? malloc(sizeof *l + strlen(full) + 1) : NULL;
  if (!l) { fail(asked, number > 0 || !file ? "out of memory" : NULL); free(full); return NULL; }
  l->number = number;
  strcpy(l->path, full);
  *strrchr(full, '/') = 0;
  for (int i = 0; i < info[2]; i++) {
    char name[256];
    ure_dl_needed(number, i, name, sizeof name);
    if (in_program(name)) continue;
    struct library *other = search(name, full, 0);
    if (!other) { free(full); free(l); return NULL; }
    ure_dl_needs(number, other->number);
  }
  free(full);
  size_t align = (size_t)1 << (info[1] < 4 ? 4 : info[1]), size = ((size_t)info[0] + align) & ~(align - 1);
  void *base = aligned_alloc(align, size);
  if (!base) { free(l); return fail(asked, "out of memory"); }
  memset(base, 0, size);
  struct linked linked;
  if (ure_dl_link(number, base, !!(flags & RTLD_GLOBAL), &linked) < 0) { free(base); free(l); return fail(asked, NULL); }
  if (linked.relocate) linked.relocate();
  /* After the addresses are filled in, before constructors change anything. */
  if (linked.tls_size) { int n = __ure_library_tls(linked.tls, linked.tls_size, align); if (n >= 0) ure_dl_tls(number, n); }
  l->base = base; l->size = size; l->next = loaded; loaded = l;
  if (linked.construct) linked.construct();
  return l;
}
void *dlopen(const char *path, int flags) { return !path || (!strchr(path, '/') && in_program(path)) ? &program : strchr(path, '/') ? load(path, path, flags) : search(path, NULL, flags); }
void *dlsym(void *restrict handle, const char *restrict name) {
  struct library *l = handle;
  intptr_t a = ure_dl_sym(l ? l->number : 0, name, strlen(name));
  return a == -1 ? fail(l && l->number ? l->path : "program", NULL) : (void *)a;
}
/* Libraries stay, as with RTLD_NODELETE: WebAssembly cannot take functions back. */
int dlclose(void *handle) { (void)handle; return 0; }

/* An address in the memory of a library belongs to it; any other, and every function, to the program, whose memory starts at 0.
   Functions are numbers in a table and not places in memory, so neither they nor their names can be told apart. */
int dladdr(const void *at, Dl_info *info) {
  static char *name;
  if (!name) {
    size_t count, size;
    char **argv = NULL, *text = NULL;
    if (!__wasi_args_sizes_get(&count, &size) && count && (argv = calloc(count + 1, sizeof *argv)) && (text = malloc(size + 1)) && !__wasi_args_get((uint8_t **)argv, (uint8_t *)text)) name = realpath(argv[0], NULL);
    if (!name && argv && text && argv[0]) name = strdup(argv[0]);
    free(argv); free(text);
    if (!name) return 0;
  }
  *info = (Dl_info){name, NULL, NULL, NULL};
  for (struct library *l = loaded; l; l = l->next) if ((const char *)at >= l->base && (const char *)at < l->base + l->size) *info = (Dl_info){l->path, l->base, NULL, NULL};
  return 1;
}
