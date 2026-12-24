// What Mono needs from its host in URE: functions between interpreted and compiled code, and the native functions that other systems keep
// in shared libraries.
#include <cstring>
#include <initializer_list>
#include <mono/jit/jit.h>
#include <mono/metadata/loader.h>
#include <coreclr_delegates.h>
#include <hostfxr.h>
extern "C" {
void *ure_call_of(char *); void *ure_callback_of(const char *, unsigned, void **);
unsigned mono_wasm_callback_shape(MonoMethod *, char *);
void mono_wasm_install_interp_to_native_callback(void *(*)(char *));
void mono_wasm_install_get_native_to_interp_tramp(void *(*)(MonoMethod *, void *));
void hostfxr_get_available_sdks(); void hostfxr_get_dotnet_environment_info(); void hostfxr_resolve_sdk2(); void hostfxr_resolve_sdk(); void hostfxr_set_error_writer();
void hostfxr_get_native_search_directories(); void hostfxr_close(); void hostfxr_get_runtime_delegate(); void hostfxr_get_runtime_properties(); void hostfxr_get_runtime_property_value(); void hostfxr_set_runtime_property_value(); void hostfxr_initialize_for_dotnet_command_line(); void hostfxr_initialize_for_runtime_config(); void hostfxr_run_app(); void hostfxr_main(); void hostfxr_main_startupinfo();
const void *ure_libc_function(const char *);
static void *back(MonoMethod *m, void *descriptor) {
  char cookie[32]; unsigned shape = mono_wasm_callback_shape(m, cookie); return ure_callback_of(cookie, shape, (void **)descriptor);
}
static struct { const char *name; void (*at)(); } fxr[] = {
#define F(n) { #n, n },
F(hostfxr_get_available_sdks) F(hostfxr_get_dotnet_environment_info) F(hostfxr_resolve_sdk2) F(hostfxr_resolve_sdk) F(hostfxr_set_error_writer) F(hostfxr_get_native_search_directories) F(hostfxr_close) F(hostfxr_get_runtime_delegate) F(hostfxr_get_runtime_properties) F(hostfxr_get_runtime_property_value) F(hostfxr_set_runtime_property_value) F(hostfxr_initialize_for_dotnet_command_line) F(hostfxr_initialize_for_runtime_config) F(hostfxr_run_app) F(hostfxr_main) F(hostfxr_main_startupinfo)
};
const void *ure_native_function(const char *library, const char *name) {
  if (!strncmp(library, "lib", 3) && strcmp(library, "libc") && strncmp(library, "libc.", 5)) library += 3;
  if (!strcmp(library, "hostfxr")) { for (auto &f : fxr) if (!strcmp(f.name, name)) return (void *)f.at; return nullptr; }
  for (const char *l : {"libc", "c", "libc.so.6", "libc.so", "m", "libm", "m.so.6", "pthread", "dl", "rt"}) if (!strcmp(library, l)) return ure_libc_function(name);
  return nullptr;
}
}
__attribute__((constructor)) static void ready() {
  mono_wasm_install_interp_to_native_callback(ure_call_of); mono_wasm_install_get_native_to_interp_tramp(back); mono_jit_set_aot_mode(MONO_AOT_MODE_INTERP_ONLY);
}
