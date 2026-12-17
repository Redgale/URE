/* Linked into WASI programs that URE builds.
   wasi-libc starts every program in "/" and hides from the host whether a path was absolute.
   Entering the folder in URE_CWD before main makes relative paths, absolute paths and getcwd() all correct.
   The folder is at descriptor 1000 (usi::PREOPENS), so that those from 3 on can be inherited, as Unix programs expect.
   The custom section tells the kernel that the program does this. */
extern char *getenv(const char *);
extern int chdir(const char *), unsetenv(const char *);
extern int __wasilibc_register_preopened_fd(int, const char *);
__attribute__((constructor)) static void ure_enter_cwd(void) {
  __wasilibc_register_preopened_fd(1000, "/");
  const char *p = getenv("URE_CWD");
  if (p) { chdir(p); unsetenv("URE_CWD"); }
}
__asm__(".section .custom_section.ure.cwd,\"\",@\n.ascii \"3\"\n");
