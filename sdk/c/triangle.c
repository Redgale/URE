/* A red triangle on blue, drawn by the GPU through OpenGL ES 2 and EGL in a URE window (ADR 0025).
   Compile with `clang triangle.c -o triangle`. It prints what GL is, the colours it reads back, and the window's size when closed. */
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <stdio.h>
#include <ure.h>

static GLuint shader(GLenum kind, const char *text) {
  GLuint s = glCreateShader(kind);
  glShaderSource(s, 1, &text, NULL);
  glCompileShader(s);
  GLint ok = 0;
  glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
  if (!ok) { char log[512]; glGetShaderInfoLog(s, sizeof log, NULL, log); printf("shader: %s\n", log); }
  return s;
}

static void pixel(const char *name, int x, int y) {
  unsigned char p[4] = { 0 };
  glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
  printf("%s %d,%d,%d,%d\n", name, p[0], p[1], p[2], p[3]);
}

int main(void) {
  int window = ure_window_open("Triangle", 240, 160);
  if (window < 0) return 1;
  EGLDisplay display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
  EGLint major, minor;
  if (!eglInitialize(display, &major, &minor)) { printf("no GPU: EGL error 0x%x\n", eglGetError()); return 2; }
  const EGLint wanted[] = { EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE };
  EGLConfig config;
  EGLint configs = 0;
  if (!eglChooseConfig(display, wanted, &config, 1, &configs) || configs < 1) { printf("no config\n"); return 3; }
  EGLSurface surface = eglCreateWindowSurface(display, config, window, NULL);
  const EGLint version[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
  EGLContext context = eglCreateContext(display, config, EGL_NO_CONTEXT, version);
  if (surface == EGL_NO_SURFACE || context == EGL_NO_CONTEXT || !eglMakeCurrent(display, surface, surface, context)) { printf("EGL error 0x%x\n", eglGetError()); return 4; }
  printf("EGL %d.%d\nGL %s\n", major, minor, (const char *)glGetString(GL_VERSION));
  printf("found glClear by name: %s\n", eglGetProcAddress("glClear") == (__eglMustCastToProperFunctionPointerType)glClear ? "yes" : "no");

  GLuint program = glCreateProgram();
  glAttachShader(program, shader(GL_VERTEX_SHADER, "attribute vec2 at; void main() { gl_Position = vec4(at, 0.0, 1.0); }"));
  glAttachShader(program, shader(GL_FRAGMENT_SHADER, "precision mediump float; uniform vec4 colour; void main() { gl_FragColor = colour; }"));
  glBindAttribLocation(program, 0, "at");
  glLinkProgram(program);
  glUseProgram(program);
  const GLfloat corners[] = { -0.5f, -0.5f, 0.5f, -0.5f, 0.0f, 0.5f };
  GLuint buffer;
  glGenBuffers(1, &buffer);
  glBindBuffer(GL_ARRAY_BUFFER, buffer);
  glBufferData(GL_ARRAY_BUFFER, sizeof corners, corners, GL_STATIC_DRAW);
  glEnableVertexAttribArray(0);
  glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 0, 0);
  glUniform4f(glGetUniformLocation(program, "colour"), 1.0f, 0.0f, 0.0f, 1.0f);

  int width = 240, height = 160, drawn = 0;
  for (ure_event e; ure_window_event(window, &e, -1) == 1;) {
    if (e.type == URE_CLOSE) { printf("%d by %d\n", width, height); return 0; }
    if (e.type == URE_RESIZE) { width = e.width; height = e.height; }
    else if (drawn) continue;
    glViewport(0, 0, width, height);
    glClearColor(0.0f, 0.0f, 1.0f, 1.0f);
    glClear(GL_COLOR_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    if (!drawn) { pixel("middle", width / 2, height / 2); pixel("corner", 2, 2); printf("error 0x%x\n", glGetError()); }
    drawn = 1;
    if (!eglSwapBuffers(display, surface)) { printf("swap: EGL error 0x%x\n", eglGetError()); return 5; }
  }
  return 0;
}
