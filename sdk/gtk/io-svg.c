/* SVG pictures for gdk-pixbuf, drawn by NanoSVG. Elsewhere librsvg does this, a large library in Rust. Shapes, gradients and
   transformations are drawn; text, filters, masks and style sheets are not.
   GTK colours its symbolic icons by wrapping them into another SVG with a style sheet: that is recognised here. */
#include "config.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <glib/gi18n-lib.h>
#include "gdk-pixbuf-private.h"
#define NANOSVG_IMPLEMENTATION
#define NANOSVG_ALL_COLOR_KEYWORDS
#include "nanosvg.h"
#define NANOSVGRAST_IMPLEMENTATION
#include "nanosvgrast.h"

#define LARGEST 8192

typedef struct {
  GdkPixbufModuleSizeFunc size;
  GdkPixbufModulePreparedFunc prepared;
  GdkPixbufModuleUpdatedFunc updated;
  gpointer data;
  GByteArray *text;
} Loading;

static GdkPixbuf *fail(GError **error, int code, const char *why) { g_set_error_literal(error, GDK_PIXBUF_ERROR, code, why); return NULL; }

/* `text` ends with a zero, and is changed. */
static GdkPixbuf *draw(char *text, GdkPixbufModuleSizeFunc size, gpointer data, GError **error) {
  static const char inside[] = "<xi:include href=\"data:text/xml;base64,";
  char *wrapped = strstr(text, inside), *icon = NULL;
  int r = 0, g = 0, b = 0, coloured = 0;
  float opacity = 1;
  if (wrapped) {
    char *start = wrapped + sizeof inside - 1, *end = strchr(start, '"'), *fill = strstr(text, "fill: rgb("), *o = strstr(text, "<g opacity=\"");
    gsize n;
    if (!end) return fail(error, GDK_PIXBUF_ERROR_CORRUPT_IMAGE, _("Invalid symbolic icon"));
    coloured = fill && sscanf(fill, "fill: rgb(%d,%d,%d)", &r, &g, &b) == 3;
    if (o) opacity = g_ascii_strtod(o + 12, NULL);
    *end = 0;
    guchar *plain = g_base64_decode(start, &n);
    icon = g_strndup((char *)plain, n);
    g_free(plain);
  }
  NSVGimage *image = nsvgParse(icon ? icon : text, "px", 96);
  g_free(icon);
  if (!image || !(image->width > 0) || !(image->height > 0)) { nsvgDelete(image); return fail(error, GDK_PIXBUF_ERROR_CORRUPT_IMAGE, _("Not a valid SVG picture")); }
  for (NSVGshape *s = image->shapes; s; s = s->next) {
    s->opacity *= opacity;
    if (!coloured) continue;
    /* Lines stay lines. Everything else is filled. */
    NSVGpaint *p = s->fill.type == NSVG_PAINT_NONE && s->stroke.type != NSVG_PAINT_NONE ? &s->stroke : &s->fill;
    p->type = NSVG_PAINT_COLOR; p->color = 0xff000000u | (unsigned)b << 16 | (unsigned)g << 8 | (unsigned)r;
    if (p == &s->fill) s->stroke.type = NSVG_PAINT_NONE;
  }
  int width = ceilf(image->width), height = ceilf(image->height);
  if (size) size(&width, &height, data);
  GdkPixbuf *made = NULL;
  /* Nobody wants to see it, only its size. */
  if (width <= 0 || height <= 0) { nsvgDelete(image); return fail(error, GDK_PIXBUF_ERROR_FAILED, _("No size")); }
  if (width <= LARGEST && height <= LARGEST) made = gdk_pixbuf_new(GDK_COLORSPACE_RGB, TRUE, 8, width, height);
  NSVGrasterizer *by = made ? nsvgCreateRasterizer() : NULL;
  if (!by) { g_clear_object(&made); nsvgDelete(image); return fail(error, GDK_PIXBUF_ERROR_INSUFFICIENT_MEMORY, _("Not enough memory for the picture")); }
  float x = width / image->width, y = height / image->height, scale = x < y ? x : y;
  gdk_pixbuf_fill(made, 0);
  nsvgRasterize(by, image, (width - image->width * scale) / 2, (height - image->height * scale) / 2, scale, gdk_pixbuf_get_pixels(made), width, height, gdk_pixbuf_get_rowstride(made));
  nsvgDeleteRasterizer(by); nsvgDelete(image);
  return made;
}

static gpointer begin(GdkPixbufModuleSizeFunc size, GdkPixbufModulePreparedFunc prepared, GdkPixbufModuleUpdatedFunc updated, gpointer data, GError **error) {
  Loading *l = g_new0(Loading, 1);
  *l = (Loading){size, prepared, updated, data, g_byte_array_new()};
  return l;
}
static gboolean more(gpointer context, const guchar *part, guint n, GError **error) { g_byte_array_append(((Loading *)context)->text, part, n); return TRUE; }
static gboolean stop(gpointer context, GError **error) {
  Loading *l = context;
  g_byte_array_append(l->text, (const guchar *)"", 1);
  GdkPixbuf *p = draw((char *)l->text->data, l->size, l->data, error);
  if (p) {
    if (l->prepared) l->prepared(p, NULL, l->data);
    if (l->updated) l->updated(p, 0, 0, gdk_pixbuf_get_width(p), gdk_pixbuf_get_height(p), l->data);
    g_object_unref(p);
  }
  g_byte_array_unref(l->text); g_free(l);
  return p != NULL;
}

void _gdk_pixbuf__svg_fill_vtable(GdkPixbufModule *m) { m->begin_load = begin; m->load_increment = more; m->stop_load = stop; }
void _gdk_pixbuf__svg_fill_info(GdkPixbufFormat *info) {
  static const GdkPixbufModulePattern signature[] = { { " <svg", "*    ", 100 }, { " <!DOCTYPE svg", "*             ", 100 }, { "<?xml", "", 60 }, { NULL, NULL, 0 } };
  static const char *types[] = { "image/svg+xml", "image/svg", "image/svg-xml", "text/xml-svg", NULL }, *extensions[] = { "svg", NULL };
  *info = (GdkPixbufFormat){ .name = "svg", .signature = (GdkPixbufModulePattern *)signature, .description = "Scalable Vector Graphics", .mime_types = (char **)types, .extensions = (char **)extensions, .flags = GDK_PIXBUF_FORMAT_SCALABLE | GDK_PIXBUF_FORMAT_THREADSAFE, .license = "MIT" };
}
