/* The compiled code of R's own packages is part of the program, so that R starts quickly. A file libs/<name>.so stands for each, because R looks for
   one before it asks for the code. What other packages bring is loaded. Takes the place of src/unix/dynload.c. */
#include <config.h>
#include <Defn.h>
#include <Rdynpriv.h>
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define LINKED(X) X(graphics) X(grDevices) X(grid) X(methods) X(parallel) X(splines) X(stats) X(tools) X(utils) X(internet) X(lapack)
#define DECLARE(n) extern void R_init_##n(DllInfo *);
LINKED(DECLARE)
static const struct linked { const char *name; void (*init)(DllInfo *); } table[] = {
#define ROW(n) { #n, R_init_##n },
    LINKED(ROW)
};
static char problem[R_PATH_MAX + 100];

static void *loadLibrary(const char *path, int asLocal, int now, const char *search)
{
    const char *base = strrchr(path, '/'); base = base ? base + 1 : path;
    const char *dot = strrchr(base, '.'); size_t n = dot ? (size_t) (dot - base) : strlen(base);
    FILE *f = fopen(path, "r");
    if (!f) { snprintf(problem, sizeof problem, "%s: cannot open shared object file: %s", path, strerror(errno)); return NULL; }
    fclose(f);
    /* Only R's own: a package from elsewhere may have the same name. */
    const char *home = getenv("R_HOME");
    if (home && !strncmp(path, home, strlen(home)))
	for (size_t i = 0; i < sizeof table / sizeof *table; i++)
	    if (strlen(table[i].name) == n && !strncmp(table[i].name, base, n)) return (void *) &table[i];
    void *h = dlopen(path, (asLocal ? RTLD_LOCAL : RTLD_GLOBAL) | (now ? RTLD_NOW : RTLD_LAZY));
    if (!h) snprintf(problem, sizeof problem, "%s", dlerror());
    return h;
}

static void closeLibrary(void *handle) { }

/* Everything else is registered by R_init_<name>. */
static DL_FUNC find(DllInfo *info, char const *name)
{
    const struct linked *l = info->handle;
    if (l < table || l >= table + sizeof table / sizeof *table) return (DL_FUNC) dlsym(info->handle, name);
    if (*name == '_') name++;
    return !strncmp(name, "R_init_", 7) && !strcmp(name + 7, l->name) ? (DL_FUNC) l->init : NULL;
}

static void getSystemError(char *buf, int len) { snprintf(buf, len, "%s", problem); }

/* Retuns the number of bytes (excluding the terminator) needed in buf.
   When bufsize is at least that + 1, buf contains the result
   with terminator. */
static size_t
getFullDLLPath(SEXP call, char *buf, size_t bufsize, const char *path)
{
    size_t needed = 0;

    if(path[0] == '~') {
	const char *expanded = R_ExpandFileName(path);
	needed = strlen(expanded);
	if (bufsize >= needed + 1)
	    strcpy(buf, expanded);
    } else if(path[0] != '/') {
#ifdef HAVE_GETCWD
	if(!getcwd(buf, bufsize))
#endif
	    /* NOTE: also when bufsize is small */
	    errorcall(call, _("cannot get working directory!"));
	needed = strlen(buf) + 1 + strlen(path);
	if (bufsize >= needed + 1) {
	    strcat(buf, "/");
	    strcat(buf, path);
	}
    }
    else {
	needed = strlen(path);
	if (bufsize >= needed + 1)
	    strcpy(buf, path);
    }
    return needed;
}

attribute_hidden void InitFunctionHashing(void)
{
    R_osDynSymbol->loadLibrary = loadLibrary;
    R_osDynSymbol->dlsym = find;
    R_osDynSymbol->closeLibrary = closeLibrary;
    R_osDynSymbol->getError = getSystemError;
    R_osDynSymbol->deleteCachedSymbols = Rf_deleteCachedSymbols;
    R_osDynSymbol->lookupCachedSymbol = Rf_lookupCachedSymbol;
    R_osDynSymbol->getFullDLLPath = getFullDLLPath;
}
