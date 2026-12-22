/* Linked into WASI programs that URE builds.
   wasi-libc starts every program in "/" and hides from the host whether a path was absolute.
   Entering the folder in URE_CWD before main makes relative paths, absolute paths and getcwd() all correct.
   The folder is at descriptor 1000 (usi::PREOPENS), so that those from 3 on can be inherited, as Unix programs expect.
   The custom section tells the kernel that the program does this. */
extern char **__wasilibc_get_environ(void);
extern int chdir(const char *);
extern int strncmp(const char *, const char *, __SIZE_TYPE__);
extern int __wasilibc_register_preopened_fd(int, const char *);
/* Replaces wasi-libc's, which takes an empty path for the current folder. There it is weak. */
extern char *__wasilibc_cwd;
extern int __wasilibc_find_abspath(const char *, const char **, const char **);
extern void *malloc(__SIZE_TYPE__), *realloc(void *, __SIZE_TYPE__);
extern void free(void *);
extern __SIZE_TYPE__ strlen(const char *);
extern void *memcpy(void *, const void *, __SIZE_TYPE__);
extern int *__errno_location(void);
int __wasilibc_find_relpath_alloc(const char *path, const char **prefix, char **to, __SIZE_TYPE__ *size, int may_grow) {
  char *joined = 0;
  const char *rest;
  if (!*path) { *__errno_location() = 44; return -1; } /* ENOENT */
  if (*path != '/') {
    while (path[0] == '.' && path[1] == '/') { path += 2; while (*path == '/') path++; }
    if (path[0] == '.' && !path[1]) path++;
    __SIZE_TYPE__ dir = strlen(__wasilibc_cwd), name = strlen(path);
    if (!(joined = malloc(dir + name + 2))) { *__errno_location() = 48; return -1; } /* ENOMEM */
    memcpy(joined, __wasilibc_cwd, dir);
    if (name && (!dir || joined[dir - 1] != '/')) joined[dir++] = '/';
    memcpy(joined + dir, path, name + 1);
    path = joined;
  }
  int fd = __wasilibc_find_abspath(path, prefix, &rest);
  if (fd >= 0) {
    __SIZE_TYPE__ need = strlen(rest) + 1;
    if (*size < need) {
      char *more = may_grow ? realloc(*to, need) : 0;
      if (more) { *to = more; *size = need; } else { *__errno_location() = may_grow ? 48 : 68; fd = -1; } /* ENOMEM, ERANGE */
    }
    if (fd >= 0) memcpy(*to, rest, need);
  }
  free(joined);
  return fd;
}
__attribute__((constructor)) static void ure_enter_cwd(void) {
  __wasilibc_register_preopened_fd(1000, "/");
  /* Without getenv and unsetenv: programs such as Bash have their own, which know other variables. */
  for (char **e = __wasilibc_get_environ(); e && *e; e++) {
    if (strncmp(*e, "URE_CWD=", 8)) continue;
    chdir(*e + 8);
    do e[0] = e[1]; while (*e++);
    break;
  }
}
__asm__(".section .custom_section.ure.cwd,\"\",@\n.ascii \"3\"\n");
