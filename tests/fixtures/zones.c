/* Dates in time zones: from TZ as a name and as rules, and from /etc/localtime. */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static void show(const char *zone, time_t t) {
  struct tm l; char b[99];
  localtime_r(&t, &l);
  strftime(b, sizeof b, "%Y-%m-%d %H:%M:%S %Z %z %j %a", &l);
  l.tm_isdst = -1;
  printf("%s %lld: %s back %d\n", zone, (long long)t, b, mktime(&l) == t);
}
int main(int argc, char **argv) {
  static const long long times[] = {0, -2000000000, 315532800, 1275250155, 1782000000, 1797960000, 2147483648LL, 4102444800LL, 5000000000LL};
  static const char *zones[] = {"UTC", "", "America/New_York", "EST5EDT", "Europe/Berlin", ":Asia/Kolkata", "Australia/Lord_Howe", "<+0330>-3:30", "XYZ-1ABC,M3.5.0,M10.5.0/3", "Africa/Casablanca", "Asia/Tokyo", "NZST-12NZDT,M9.5.0,M4.1.0/3", "America/Sao_Paulo"};
  if (argc > 1) { for (size_t i = 0; i < sizeof times / sizeof *times; i++) show(argv[1], times[i]); return 0; }
  for (size_t z = 0; z < sizeof zones / sizeof *zones; z++) {
    setenv("TZ", zones[z], 1); tzset();
    if (z < 5) printf("== %s: %s %s %ld %d\n", zones[z], tzname[0], tzname[1], timezone, daylight);
    for (size_t i = 0; i < sizeof times / sizeof *times; i++) if (times[i] >= 0 || !strchr(zones[z], ',')) show(zones[z], times[i]); /* glibc applies rules only from 1970 */
  }
  /* A time that a clock change leaves out, and one that it makes happen twice. */
  setenv("TZ", "Europe/Berlin", 1);
  for (int m = 2; m <= 9; m += 7) for (int d = m == 2 ? 0 : -1; d < 2; d++) {
    struct tm t = {.tm_year = 126, .tm_mon = m, .tm_mday = m == 2 ? 29 : 25, .tm_hour = 2, .tm_min = 30, .tm_isdst = d};
    long long s = mktime(&t); printf("%d %d: %lld %d:%d %d %ld\n", m, d, s, t.tm_hour, t.tm_min, t.tm_isdst, (long)t.tm_gmtoff);
  }
  return 0;
}
