"""Makes URE's GL and EGL headers from Khronos's (docs: ADR 0025): each function is redeclared as an import of ure_gl with its
own name, which wasm-ld needs to leave it undefined; and eglGetProcAddress finds them by name. Run it after updating Khronos's."""
import os, re
here = os.path.dirname(os.path.abspath(__file__))
def protos(path, api, entry):
    text = open(os.path.join(here, path)).read()
    return re.findall(rf'^{api} (.*?){entry} (\w+) \((.*?)\);', text, re.M)
def write(path, text): open(os.path.join(here, path), 'w').write(text)
def redeclare(items):
    return ''.join(f'__attribute__((import_module("ure_gl"), import_name("{n}"))) {ret.strip()} {n}({args});\n' for ret, n, args in items)
gl2, gl3 = protos('GLES2/gl2-khronos.h', 'GL_APICALL', 'GL_APIENTRY'), protos('GLES3/gl3-khronos.h', 'GL_APICALL', 'GL_APIENTRY')
egl = [p for p in protos('EGL/egl-khronos.h', 'EGLAPI', 'EGLAPIENTRY') if p[1] != 'eglGetProcAddress']
head = '/* Made by imports.py from Khronos\'s header: URE\'s GL functions are imports of ure_gl, which URE makes over WebGL2 (ADR 0025). */\n'
for name, guard, khronos, items in [('GLES2/gl2.h', 'URE_GLES2_H', 'GLES2/gl2-khronos.h', gl2), ('GLES3/gl3.h', 'URE_GLES3_H', 'GLES3/gl3-khronos.h', gl3)]:
    write(name, f'{head}#ifndef {guard}\n#define {guard}\n#include <{khronos}>\n#ifdef __cplusplus\nextern "C" {{\n#endif\n{redeclare(items)}#ifdef __cplusplus\n}}\n#endif\n#endif\n')
rows = ',\n'.join(f'    {{ "{n}", (__eglMustCastToProperFunctionPointerType) {n} }}' for _, n, _ in gl3 + egl)
write('EGL/egl.h', f'''{head}/* eglGetProcAddress is written here, since only the program knows its functions' addresses. It finds GLES 3.0's and EGL's. */
#ifndef URE_EGL_H
#define URE_EGL_H
#define eglGetProcAddress ure_unused_eglGetProcAddress
#include <EGL/egl-khronos.h>
#undef eglGetProcAddress
#include <GLES3/gl3.h>
#include <string.h>
#ifdef __cplusplus
extern "C" {{
#endif
{redeclare(egl)}static inline __eglMustCastToProperFunctionPointerType eglGetProcAddress(const char *name) {{
  static const struct {{ const char *name; __eglMustCastToProperFunctionPointerType f; }} all[] = {{
{rows}
  }};
  for (size_t i = 0; name && i < sizeof all / sizeof all[0]; i++) if (!strcmp(all[i].name, name)) return all[i].f;
  return 0;
}}
#ifdef __cplusplus
}}
#endif
#endif
''')
# Their WebAssembly types, for a library that takes a function's address without calling it (crates/runtime/src/dl.js):
# i is i32, j is i64, f is f32; the result follows the colon.
def wasm(t):
    t = re.sub(r'\b(const|struct)\b', '', t).strip()
    if '*' in t or t.endswith('[]'): return 'i'
    t = re.sub(r'\s+\w+$', '', t) if ' ' in t else t
    if t in ('GLfloat', 'GLclampf'): return 'f'
    if t in ('GLint64', 'GLuint64', 'EGLTime', 'GLint64EXT', 'GLuint64EXT'): return 'j'
    return '' if t == 'void' else 'i'
def kind(ret, args):
    params = '' if args.strip() == 'void' else ''.join(wasm(a) for a in args.split(','))
    return params + ':' + wasm(ret)
types = ',\n'.join(f'  {n}: \'{kind(ret, args)}\'' for ret, n, args in gl3 + egl)
open(os.path.join(here, '../../../crates/runtime/src/gl-types.js'), 'w').write(f'''// Made by sdk/c/khronos/imports.py from Khronos's headers: the WebAssembly type of each GLES 3.0 and EGL function, as params:result,
// with i for i32, j for i64 and f for f32. dl.js needs them to put one of gl.js's functions in the program's table.
const GL_TYPES = {{
{types}
}};
''')
print(len(gl2), len(gl3), len(egl))
