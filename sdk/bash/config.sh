#!/bin/sh
# What configure cannot find out when it builds for another system than it runs on. Argument: the config.h it made.
set -e
for change in '/\* #undef HAVE_C_BOOL \*/|#define HAVE_C_BOOL 1' 'WEXITSTATUS_OFFSET 0|WEXITSTATUS_OFFSET 8' '/\* #undef HAVE_PRINTF_A_FORMAT \*/|#define HAVE_PRINTF_A_FORMAT 1' '#define GETCWD_BROKEN 1|/* #undef GETCWD_BROKEN */' '/\* #undef HAVE_CHOWN \*/|#define HAVE_CHOWN 1'; do
	grep -q "${change%%|*}" "$1" || { echo "config.h has no ${change%%|*}" >&2; exit 1; }
	sed "s|$change|" "$1" > "$1.new"
	mv "$1.new" "$1"
done
