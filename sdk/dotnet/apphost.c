/*
 * What `./app` is that `dotnet build` makes beside app.dll: it finds .NET as Microsoft's app host does (DOTNET_ROOT_WASM, DOTNET_ROOT, where it
 * was installed) and starts it with the library whose name the SDK writes over the text below. The runtime is not a library that this could
 * load, so `dotnet` takes the place of this program, and hears in two variables for whom it stands.
 */
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/stat.h>

/* SHA-256 of "foobar", which the SDK looks for. */
static volatile char app[1025] = "c3ab8ff13720e8ad9047dd39466b3c89" "74e592c2fa383d4a3960714caef0c4f2";

static int is(const char *root, char *dotnet)
{
	struct stat s;
	return root && *root && snprintf(dotnet, PATH_MAX, "%s/dotnet", root) < PATH_MAX && !stat(dotnet, &s) && S_ISREG(s.st_mode);
}
int main(int argc, char **argv)
{
	char self[PATH_MAX], library[PATH_MAX + 1025], dotnet[PATH_MAX];
	ssize_t n = readlink("/proc/self/exe", self, sizeof self - 1);
	(void)argc;
	if (n < 0) return fprintf(stderr, "Failed to resolve full path of the current executable: %s\n", strerror(errno)), 133;
	self[n] = 0;
	if (!strncmp((char *)app, "c3ab8ff13720e8ad", 16)) return fprintf(stderr, "This executable is not bound to a managed DLL to execute.\n"), 149;
	snprintf(library, sizeof library, "%.*s%s", (int)(strrchr(self, '/') + 1 - self), self, (char *)app);
	if (access(library, F_OK)) return fprintf(stderr, "The application to execute does not exist: '%s'.\n", library), 147;
	const char *root = getenv("DOTNET_ROOT_WASM");
	if (!root || !*root) root = getenv("DOTNET_ROOT");
	if (!(root && *root ? is(root, dotnet) : is("/usr/share/dotnet", dotnet) || is("/usr/lib/dotnet", dotnet)))
		return fprintf(stderr, "You must install or update .NET to run this application.\n\nApp: %s\nArchitecture: wasm\n.NET location: %s\n", self, root && *root ? root : "/usr/share/dotnet"), 131;
	setenv("URE_DOTNET_HOST", self, 1); setenv("URE_DOTNET_APP", library, 1);
	execv(dotnet, argv);
	return fprintf(stderr, "%s: %s\n", dotnet, strerror(errno)), 131;
}
