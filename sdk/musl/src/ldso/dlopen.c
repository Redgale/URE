/* Loading shared libraries. The linking itself is in crates/runtime/src/dl.js. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "ure_threads.h"
#define FROM_URE(n) __attribute__((__import_module__("ure_v0"), __import_name__(n)))
FROM_URE("dl_error") int ure_dl_error(char *to, size_t size);
FROM_URE("dl_open") int ure_dl_open(const void *file, size_t n, int size_alignment_needed[3]);
FROM_URE("dl_needed") int ure_dl_needed(int lib, int i, char *to, size_t size);
FROM_URE("dl_copy") void ure_dl_copy(int lib);
FROM_URE("dl_ready") int ure_dl_ready(void);
FROM_URE("dl_needs") void ure_dl_needs(int lib, int other);
/* What dl_link says of a library: two functions to call, or 0, and where its thread-local variables are, with their size, or 0. */
struct linked { void (*relocate)(void), (*construct)(void); char *tls; size_t tls_size; };
FROM_URE("dl_link") int ure_dl_link(int lib, void *base, int global, struct linked *out);
FROM_URE("dl_tls") void ure_dl_tls(int lib, int number);
FROM_URE("dl_global") void ure_dl_global(int lib);
FROM_URE("dl_sym") intptr_t ure_dl_sym(int lib, const char *name, size_t n);

struct library { struct library *next; int number; char *base; size_t size; char path[]; };
static struct library *loaded, program;
static char message[1024], told[1024];
static int failed;
static void *fail(const char *what, const char *why) {
  char reason[800];
  if (!why) { ure_dl_error(reason, sizeof reason); why = reason; }
  snprintf(message, sizeof message, "%s: %s", what, why); failed = 1; return NULL;
}
char *dlerror(void) { if (!failed) return NULL; failed = 0; return strcpy(told, message); }

/* The first values of the libraries' thread-local variables. Each thread gets its own copy when it first has a turn after a library was loaded. */
static struct { char *image; size_t size, align; } *library_tls;
static int library_tls_count;
static _Thread_local char **mine;
static _Thread_local int have;
static int keep(const char *at, size_t size, size_t align) {
  void *more = realloc(library_tls, (library_tls_count + 1) * sizeof *library_tls); char *image = malloc(size);
  if (more) library_tls = more;
  if (!more || !image) { free(image); return -1; }
  memcpy(image, at, size); library_tls[library_tls_count].image = image; library_tls[library_tls_count].size = size; library_tls[library_tls_count].align = align;
  return library_tls_count++;
}
__attribute__((export_name("ure_thread_library"))) char *ure_thread_library(int n) {
  if (n < 0 || n >= library_tls_count) return NULL;
  if (n >= have) {
    char **more = realloc(mine, library_tls_count * sizeof *more); if (!more) return library_tls[n].image;
    memset(more + have, 0, (library_tls_count - have) * sizeof *more); mine = more; have = library_tls_count;
  }
  if (!mine[n]) {
    size_t align = library_tls[n].align, size = (library_tls[n].size + align - 1) & ~(align - 1);
    if (!(mine[n] = aligned_alloc(align, size))) return library_tls[n].image;
    memcpy(mine[n], library_tls[n].image, library_tls[n].size);
  }
  return mine[n];
}
/* These are part of every program built with -rdynamic. */
static int in_program(const char *name) {
  static const char *const names[] = {"libc.so", "libm.so", "libdl.so", "libpthread.so", "librt.so", "libutil.so", "libsetjmp.so", NULL};
  for (const char *const *n = names; *n; n++) if (!strncmp(name, *n, strlen(*n))) return 1;
  return 0;
}
static struct library *load(const char *asked, const char *path, int flags);
/* The folders that a library, or the program (0), says it needs others from, with a colon after each. `origin` is its own. */
static char *folders(int number, const char *origin) {
  char one[1024], *all = NULL; size_t n = 0;
  FILE *f = NULL;
  for (int i = -1; ure_dl_needed(number, i, one, sizeof one) >= 0; i--) {
    if (!f && !(f = open_memstream(&all, &n))) return NULL;
    for (char *p = one; *p;) {
      int own = !strncmp(p, "$ORIGIN", 7) ? 7 : !strncmp(p, "${ORIGIN}", 9) ? 9 : 0;
      if (own) fputs(origin, f), p += own; else fputc(*p++, f);
    }
    fputc(':', f);
  }
  if (f) fclose(f);
  return all;
}
/* In LD_LIBRARY_PATH, where the one that needs it says or beside it, or where libraries are installed. */
static struct library *search(const char *name, const char *told_by, const char *beside, int flags) {
  const char *places[] = {getenv("LD_LIBRARY_PATH"), told_by, beside, "/usr/local/lib:/usr/lib:/usr/lib/wasm32-linux-musl"};
  char path[4096];
  for (int i = 0; i < 4; i++) for (const char *p = places[i]; p && *p;) {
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
  char *told_by = folders(number, full);
  for (int i = 0; i < info[2]; i++) {
    char name[256];
    ure_dl_needed(number, i, name, sizeof name);
    if (in_program(name)) continue;
    struct library *other = search(name, told_by, full, flags & RTLD_GLOBAL);
    if (!other) { free(told_by); free(full); free(l); return NULL; }
    ure_dl_needs(number, other->number);
  }
  free(told_by); free(full);
  size_t align = (size_t)1 << (info[1] < 4 ? 4 : info[1]), size = ((size_t)info[0] + align) & ~(align - 1);
  void *base = aligned_alloc(align, size);
  if (!base) { free(l); return fail(asked, "out of memory"); }
  memset(base, 0, size);
  struct linked linked;
  if (ure_dl_link(number, base, !!(flags & RTLD_GLOBAL), &linked) < 0) { free(base); free(l); return fail(asked, NULL); }
  if (linked.relocate) linked.relocate();
  ure_dl_copy(number);
  /* After the addresses are filled in, before constructors change anything. */
  if (linked.tls_size) { int n = keep(linked.tls, linked.tls_size, align); if (n >= 0) ure_dl_tls(number, n); }
  l->base = base; l->size = size; l->next = loaded; loaded = l;
  if (linked.construct) linked.construct();
  return l;
}
void *dlopen(const char *path, int flags) { return !path || (!strchr(path, '/') && in_program(path)) ? &program : strchr(path, '/') ? load(path, path, flags) : search(path, NULL, NULL, flags); }
/* Before anything of the program runs: the libraries it was linked with. */
hidden void __ure_libraries_begin(void) {
  char name[1024], own[4096] = "";
  if (ure_dl_needed(0, 0, name, sizeof name) < 0) return;
  ssize_t n = readlink("/proc/self/exe", own, sizeof own - 1);
  char *end = n > 0 ? strrchr(own, '/') : NULL, *told_by;
  if (end) *end = 0;
  told_by = folders(0, own);
  int well = 1;
  for (int i = 0; well && ure_dl_needed(0, i, name, sizeof name) >= 0; i++) if (!in_program(name)) well = !!(strchr(name, '/') ? load(name, name, RTLD_GLOBAL) : search(name, told_by, NULL, RTLD_GLOBAL));
  free(told_by);
  extern char *program_invocation_name;
  if (well && ure_dl_ready() < 0) { fail(program_invocation_name, NULL); dprintf(2, "%s: symbol lookup error: %s\n", program_invocation_name, message); _exit(127); }
  if (well) return;
  dprintf(2, "%s: error while loading shared libraries: %s\n", program_invocation_name, message);
  _exit(127);
}
void *dlsym(void *restrict handle, const char *restrict name) {
  if (handle == RTLD_NEXT) return fail("RTLD_NEXT", "not known in URE: there is one C library, and nothing comes before it");
  struct library *l = handle;
  int n = l ? l->number : 0;
  intptr_t a = ure_dl_sym(n, name, strlen(name));
  /* Clang gives main a name by its parameters. */
  if (a == -1 && !n && !strcmp(name, "main")) a = ure_dl_sym(0, "__main_argc_argv", 16);
  if (a == -1 && !n && !strcmp(name, "main")) a = ure_dl_sym(0, "__original_main", 15);
  return a == -1 ? fail(l && l->number ? l->path : "program", NULL) : (void *)a;
}
/* Libraries stay, as with RTLD_NODELETE: WebAssembly cannot take functions back. */
int dlclose(void *handle) { (void)handle; return 0; }

/* An address in the memory of a library belongs to it; any other, and every function, to the program, whose memory starts at 0.
   Functions are numbers in a table and not places in memory, so neither they nor their names can be told apart. */
int dladdr(const void *at, Dl_info *info) {
  static char name[4096];
  if (!*name && readlink("/proc/self/exe", name, sizeof name - 1) < 0) return 0;
  *info = (Dl_info){name, NULL, NULL, NULL};
  for (struct library *l = loaded; l; l = l->next) if ((const char *)at >= l->base && (const char *)at < l->base + l->size) *info = (Dl_info){l->path, l->base, NULL, NULL};
  return 1;
}
int dlinfo(void *handle, int request, void *result) { fail("dlinfo", "not known in URE"); return -1; }
/* A thread that ends gives its copies back (src/ure/signal.c). */
hidden void __ure_libraries_end(void) { for (int i = 0; i < have; i++) free(mine[i]); free(mine); mine = NULL; have = 0; }
