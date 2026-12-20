/* URE's: EGL functions are imports of the module ure_gl, which URE's runtime makes over WebGL2 (docs: ADR 0025).
   A window is a URE window's descriptor (<ure.h>); there is one display and no pixmaps. */
#ifndef __eglplatform_h_
#define __eglplatform_h_
#include <KHR/khrplatform.h>
#ifndef EGLAPI
#define EGLAPI __attribute__((import_module("ure_gl")))
#endif
#define EGLAPIENTRY
#define EGLAPIENTRYP EGLAPIENTRY *
typedef int EGLNativeDisplayType;
typedef int EGLNativePixmapType;
typedef int EGLNativeWindowType;
typedef EGLNativeDisplayType NativeDisplayType;
typedef EGLNativePixmapType NativePixmapType;
typedef EGLNativeWindowType NativeWindowType;
typedef khronos_int32_t EGLint;
#define EGL_CAST(type, value) ((type) (value))
#endif
