/* Linked into WASI programs that URE builds.
   wasi-libc starts every program in "/" and hides from the host whether a path was absolute.
   Entering $PWD before main makes relative paths, absolute paths and getcwd() all correct.
   The custom section tells the kernel that the program does this. */
extern char *getenv(const char *);
extern int chdir(const char *);
__attribute__((constructor)) static void ure_enter_cwd(void) {
  const char *p = getenv("PWD");
  if (p && *p == '/') chdir(p);
}
__asm__(".section .custom_section.ure.cwd,\"\",@\n.ascii \"1\"\n");
