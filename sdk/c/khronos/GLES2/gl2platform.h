/* URE's: GL functions are imports of the module ure_gl, which URE's runtime makes over WebGL2 (docs: ADR 0025). */
#ifndef GLES2_GL2PLATFORM_H_
#define GLES2_GL2PLATFORM_H_
#include <KHR/khrplatform.h>
#ifndef GL_APICALL
#define GL_APICALL __attribute__((import_module("ure_gl")))
#endif
#ifndef GL_APIENTRY
#define GL_APIENTRY
#endif
#endif
