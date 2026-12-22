/* Time zones, from /etc/localtime, /usr/share/zoneinfo and TZ. The C library for WASI knows only UTC: these two functions,
   __secs_to_zone and __tm_to_tzname, take the place of its own, and all that it has for dates calls them.

   Adapted from musl 1.2.6 (src/time/__tz.c):
   Copyright (c) 2005-2020 Rich Felker, et al.
   Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files
   (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify,
   merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
   furnished to do so, subject to the following conditions: The above copyright notice and this permission notice shall be included
   in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
   IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
   NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
   CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE. */
#include <ctype.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#define NAME 6
#ifdef WRAPPED
/* Linked into a Rust program with --wrap, as the C library that comes with Rust cannot be left out. */
#define __secs_to_zone __wrap___secs_to_zone
#define __tm_to_tzname __wrap___tm_to_tzname
extern const char __utc[];
#else
const char __utc[] = "UTC";
#endif
long long __year_to_secs(long long year, int *is_leap);
int __month_to_secs(int month, int is_leap);

long timezone;
int daylight;
char *tzname[2] = {(char *)"UTC", (char *)"UTC"};
static char std_name[NAME + 1], dst_name[NAME + 1];
static int dst_off, r0[5], r1[5];
static const unsigned char *zi, *trans, *which, *types, *abbrevs, *abbrevs_end;
static char *old_tz;

static int getint(const char **p)
{
	unsigned x;
	for (x=0; **p-'0'<10U; (*p)++) x = **p-'0' + 10*x;
	return x;
}

static int getoff(const char **p)
{
	int neg = 0;
	if (**p == '-') {
		++*p;
		neg = 1;
	} else if (**p == '+') {
		++*p;
	}
	int off = 3600*getint(p);
	if (**p == ':') {
		++*p;
		off += 60*getint(p);
		if (**p == ':') {
			++*p;
			off += getint(p);
		}
	}
	return neg ? -off : off;
}

static void getrule(const char **p, int rule[5])
{
	int r = rule[0] = **p;

	if (r!='M') {
		if (r=='J') ++*p;
		else rule[0] = 0;
		rule[1] = getint(p);
	} else {
		++*p; rule[1] = getint(p);
		++*p; rule[2] = getint(p);
		++*p; rule[3] = getint(p);
	}

	if (**p=='/') {
		++*p;
		rule[4] = getoff(p);
	} else {
		rule[4] = 7200;
	}
}

static void getname(char *d, const char **p)
{
	int i;
	if (**p == '<') {
		++*p;
		for (i=0; (*p)[i] && (*p)[i]!='>'; i++)
			if (i<NAME) d[i] = (*p)[i];
		if ((*p)[i]) ++*p;
	} else {
		for (i=0; ((*p)[i]|32)-'a'<26U; i++)
			if (i<NAME) d[i] = (*p)[i];
	}
	*p += i;
	d[i<NAME?i:NAME] = 0;
}

#define VEC(...) ((const unsigned char[]){__VA_ARGS__})

static uint32_t zi_read32(const unsigned char *z)
{
	return (unsigned)z[0]<<24 | z[1]<<16 | z[2]<<8 | z[3];
}

static size_t zi_dotprod(const unsigned char *z, const unsigned char *v, size_t n)
{
	size_t y;
	uint32_t x;
	for (y=0; n; n--, z+=4, v++) {
		x = zi_read32(z);
		y += x * *v;
	}
	return y;
}

/* A whole file, to be freed. */
static unsigned char *whole(const char *path, size_t *size) {
  struct stat s;
  int e = errno, fd = open(path, O_RDONLY | O_CLOEXEC);
  unsigned char *b = NULL;
  if (fd >= 0) {
    if (!fstat(fd, &s) && s.st_size >= 44 && s.st_size < 1 << 20 && (b = malloc(s.st_size)) != NULL) {
      size_t n = 0; ssize_t r;
      while (n < (size_t)s.st_size && (r = read(fd, b + n, s.st_size - n)) > 0) n += r;
      if (n != (size_t)s.st_size || memcmp(b, "TZif", 4)) { free(b); b = NULL; }
      *size = n;
    }
    close(fd);
  }
  errno = e;
  return b;
}
static unsigned char *zone_file(const char *s, size_t *size) {
  static const char dir[] = "/usr/share/zoneinfo/";
  char path[sizeof dir + 255];
  if (*s == ':') s++;
  if (*s == '/' || *s == '.') return whole(s, size);
  if (strlen(s) > 255 || strchr(s, '.')) return NULL;
  return whole(strcat(strcpy(path, dir), s), size);
}

void tzset(void) {
  const char *s = getenv("TZ"), *p;
  size_t size = 0;
  if (!s) s = "/etc/localtime";
  if (!*s) s = __utc;
  if (old_tz && !strcmp(s, old_tz)) return;
  char *now = strdup(s);
  if (!now) return;
  s = now;

  char name[NAME + 1];
  unsigned char *map = NULL;
  p = s;
  getname(name, &p);
  if (*s == ':' || p == s || !(*p == '+' || *p == '-' || isdigit(*p) || !strcmp(name, "UTC") || !strcmp(name, "GMT"))) {
    if (!(map = zone_file(s, &size))) s = __utc;
  } else if (*p && !strchr(s, ',')) {
    /* EST5EDT and the like: the file knows the rules of the past too. */
    map = zone_file(s, &size);
  }
  /* What was read before is not freed: a struct tm may point to its names. */
  free(old_tz); old_tz = now;
  for (int i = 0; i < 5; i++) r0[i] = r1[i] = 0;
  zi = map;
  if (map) {
    int scale = 2;
    if (map[4] != '1') {
      size_t skip = zi_dotprod(zi + 20, VEC(1, 1, 8, 5, 6, 1), 6);
      trans = zi + skip + 44 + 44;
      scale++;
    } else trans = zi + 44;
    which = trans + (zi_read32(trans - 12) << scale);
    types = which + zi_read32(trans - 12);
    abbrevs = types + 6 * zi_read32(trans - 8);
    abbrevs_end = abbrevs + zi_read32(trans - 4);
    if (zi[size - 1] == '\n') {
      for (s = (const char *)zi + size - 2; *s != '\n'; s--) ;
      s++;
    } else {
      tzname[0] = tzname[1] = 0;
      daylight = timezone = dst_off = 0;
      for (const unsigned char *t = types; t < abbrevs; t += 6) {
        if (!t[4] && !tzname[0]) { tzname[0] = (char *)abbrevs + t[5]; timezone = -zi_read32(t); }
        if (t[4] && !tzname[1]) { tzname[1] = (char *)abbrevs + t[5]; dst_off = -zi_read32(t); daylight = 1; }
      }
      if (!tzname[0]) tzname[0] = tzname[1];
      if (!tzname[0]) tzname[0] = (char *)__utc;
      if (!daylight) { tzname[1] = tzname[0]; dst_off = timezone; }
      return;
    }
  }
  getname(std_name, &s);
  tzname[0] = std_name;
  timezone = getoff(&s);
  getname(dst_name, &s);
  tzname[1] = dst_name;
  if (dst_name[0]) {
    daylight = 1;
    dst_off = *s == '+' || *s == '-' || *s - '0' < 10U ? getoff(&s) : timezone - 3600;
    /* The rules of the United States, as in glibc. */
    if (*s != ',') s = ",M3.2.0,M11.1.0";
  } else {
    daylight = 0;
    dst_off = timezone;
    /* As in glibc: both names are the same. */
    tzname[1] = std_name;
  }
  if (*s == ',') s++, getrule(&s, r0);
  if (*s == ',') s++, getrule(&s, r1);
}

/* Search zoneinfo rules to find the one that applies to the given time,
 * and determine alternate opposite-DST-status rule that may be needed. */

static size_t scan_trans(long long t, int local, size_t *alt)
{
	int scale = 3 - (trans == zi+44);
	uint64_t x;
	int off = 0;

	size_t a = 0, n = (which-trans)>>scale, m;

	if (!n) {
		if (alt) *alt = 0;
		return 0;
	}

	/* Binary search for 'most-recent rule before t'. */
	while (n > 1) {
		m = a + n/2;
		x = zi_read32(trans + (m<<scale));
		if (scale == 3) x = x<<32 | zi_read32(trans + (m<<scale) + 4);
		else x = (int32_t)x;
		if (local) off = (int32_t)zi_read32(types + 6 * which[m-1]);
		if (t - off < (int64_t)x) {
			n /= 2;
		} else {
			a = m;
			n -= n/2;
		}
	}

	/* First and last entry are special. First means to use lowest-index
	 * non-DST type. Last means to apply POSIX-style rule if available. */
	n = (which-trans)>>scale;
	if (a == n-1) return -1;
	if (a == 0) {
		x = zi_read32(trans);
		if (scale == 3) x = x<<32 | zi_read32(trans + 4);
		else x = (int32_t)x;
		/* Find the lowest non-DST type, or 0 if none. */
		size_t j = 0;
		for (size_t i=abbrevs-types; i; i-=6) {
			if (!types[i-6+4]) j = i-6;
		}
		if (local) off = (int32_t)zi_read32(types + j);
		/* If t is before first transition, use the above-found type
		 * and the index-zero (after transition) type as the alt. */
		if (t - off < (int64_t)x) {
			if (alt) *alt = which[0];
			return j/6;
		}
	}

	/* Try to find a neighboring opposite-DST-status rule. */
	if (alt) {
		if (a && types[6*which[a-1]+4] != types[6*which[a]+4])
			*alt = which[a-1];
		else if (a+1<n && types[6*which[a+1]+4] != types[6*which[a]+4])
			*alt = which[a+1];
		else
			*alt = which[a];
	}

	return which[a];
}

static int days_in_month(int m, int is_leap)
{
	if (m==2) return 28+is_leap;
	else return 30+((0xad5>>(m-1))&1);
}

/* Convert a POSIX DST rule plus year to seconds since epoch. */

static long long rule_to_secs(const int *rule, int year)
{
	int is_leap;
	long long t = __year_to_secs(year, &is_leap);
	int x, m, n, d;
	if (rule[0]!='M') {
		x = rule[1];
		if (rule[0]=='J' && (x < 60 || !is_leap)) x--;
		t += 86400 * x;
	} else {
		m = rule[1];
		n = rule[2];
		d = rule[3];
		t += __month_to_secs(m-1, is_leap);
		long long past = (t + 4*86400) % (7*86400);
		int wday = (past < 0 ? past + 7*86400 : past) / 86400; /* also before 1970 */
		int days = d - wday;
		if (days < 0) days += 7;
		if (n == 5 && days+28 >= days_in_month(m, is_leap)) n = 4;
		t += 86400 * (days + 7*(n-1));
	}
	t += rule[4];
	return t;
}

/* Determine the time zone in effect for a given time in seconds since the
 * epoch. It can be given in local or universal time. The results will
 * indicate whether DST is in effect at the queried time, and will give both
 * the GMT offset for the active zone/DST rule and the opposite DST. This
 * enables a caller to efficiently adjust for the case where an explicit
 * DST specification mismatches what would be in effect at the time. */

void __secs_to_zone(long long t, int local, int *isdst, int *offset, long *oppoff, const char **zonename)
{
	tzset();

	if (zi) {
		size_t alt, i = scan_trans(t, local, &alt);
		if (i != -1) {
			*isdst = types[6*i+4];
			*offset = (int32_t)zi_read32(types+6*i);
			*zonename = (const char *)abbrevs + types[6*i+5];
			if (oppoff) *oppoff = (int32_t)zi_read32(types+6*alt);
					return;
		}
	}

	if (!daylight) goto std;

	/* FIXME: may be broken if DST changes right at year boundary?
	 * Also, this could be more efficient.*/
	long long y = t / 31556952 + 70;
	while (__year_to_secs(y, 0) > t) y--;
	while (__year_to_secs(y+1, 0) < t) y++;

	long long t0 = rule_to_secs(r0, y);
	long long t1 = rule_to_secs(r1, y);

	if (!local) {
		t0 += timezone;
		t1 += dst_off;
	}
	if (t0 < t1) {
		if (t >= t0 && t < t1) goto dst;
		goto std;
	} else {
		if (t >= t1 && t < t0) goto std;
		goto dst;
	}
std:
	*isdst = 0;
	*offset = -timezone;
	if (oppoff) *oppoff = -dst_off;
	*zonename = tzname[0];
	return;
dst:
	*isdst = 1;
	*offset = -dst_off;
	if (oppoff) *oppoff = -timezone;
	*zonename = tzname[1];
}

const char *__tm_to_tzname(const struct tm *tm) {
  const char *p = tm->__tm_zone;
  tzset();
  if (p != __utc && p != tzname[0] && p != tzname[1] && (!zi || (uintptr_t)p - (uintptr_t)abbrevs >= (uintptr_t)(abbrevs_end - abbrevs))) p = "";
  return p;
}
