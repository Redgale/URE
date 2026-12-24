// Conversion between character sets, above all of what a set does not have. Prints the same on Linux and in URE.
#include <errno.h>
#include <iconv.h>
#include <locale.h>
#include <stdio.h>
#include <string.h>

static void in(const char *to, const char *from, const char *text, size_t length, size_t room) {
  iconv_t cd = iconv_open(to, from);
  printf("%s to %s: ", from, to);
  if (cd == (iconv_t)-1) { printf("%s\n", strerror(errno)); return; }
  char out[200], *i = (char *)text, *o = out; size_t left = length, space = room; errno = 0;
  size_t r = iconv(cd, &i, &left, &o, &space); int e = errno;
  if (r != (size_t)-1) r = iconv(cd, 0, 0, &o, &space) == (size_t)-1 ? 99 : r;
  printf("%d %s, %zu left, [", (int)r, r != (size_t)-1 ? "fine" : e == EILSEQ ? "EILSEQ" : e == EINVAL ? "EINVAL" : e == E2BIG ? "E2BIG" : "?", left);
  for (char *c = out; c < o; c++) printf(*c >= ' ' && *c < 127 ? "%c" : "\\%02x", *c & 255);
  printf("]\n"); iconv_close(cd);
}
#define IN(to, from, text) in(to, from, text, sizeof text - 1, sizeof(char[200]))

int main(void) {
  for (int utf8 = 0; utf8 < 2; utf8++) {
    printf("%s\n", setlocale(LC_ALL, utf8 ? "C.UTF-8" : "C") ? "locale" : "no such locale");
    IN("ASCII", "UTF-8", "plain"); IN("ASCII", "UTF-8", "a\u00e7\u00facar"); IN("ISO-8859-1", "UTF-8", "a\u00e7 \u20ac5"); IN("ISO-8859-15", "UTF-8", "a\u00e7 \u20ac5"); IN("CP1252", "UTF-8", "\u201cx\u201d \u4e2d");
    IN("KOI8-R", "UTF-8", "\u043f\u0440\u0438 \u4e2d"); IN("EUC-JP", "UTF-8", "\u65e5\u672c \u20ac"); IN("SHIFT_JIS", "UTF-8", "\u65e5\u672c \u20ac");
    IN("ASCII//TRANSLIT", "UTF-8", "\u201cx\u201d \u2013 \u20ac5 \u2026 \u4e2d"); IN("ASCII//TRANSLIT", "UTF-8", "\u00e7\u00df\u0141\u00f3d\u017a \ufb01 \u2122 \u00bd"); IN("ISO-8859-1//TRANSLIT", "UTF-8", "\u00e7 \u201cx\u201d \u20ac5"); IN("ASCII//IGNORE", "UTF-8", "a\u00e7b\u4e2dc"); IN("ISO-8859-1//IGNORE", "UTF-8", "\u00e7\u4e2dc");
    IN("UTF-8", "ASCII", "a\xe7z"); IN("UTF-8", "UTF-8", "ab\xff""c"); IN("UTF-8", "UTF-8", "ab\xe4\xb8"); IN("UTF-8", "ISO-8859-1", "a\xe7z"); IN("UTF-8//IGNORE", "UTF-8", "ab\xff""c");
    IN("UTF-16LE", "UTF-8", "a\U0001f600"); IN("UTF-16", "UTF-8", "ab"); IN("UTF-32", "UTF-8", "a"); IN("UCS-2LE", "UTF-8", "a\U0001f600"); IN("UTF-8", "UTF-16", "\xff\xfe" "a\0"); IN("UTF-8", "UTF-16", "a\0"); IN("nothing", "UTF-8", "a"); IN("WCHAR_T", "UTF-8", "\u20ac");
    in("ISO-8859-1", "UTF-8", "abcdef", 6, 3); in("ASCII", "UTF-8", "abc\u00e7", 5, 3);
  }
  return 0;
}
