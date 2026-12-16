run() { echo "\$ make $*"; make "$@" 2>&1; echo "code $?"; }
run; run; echo changed > src/b.c; touch -d 2040-01-01 src/b.c; run -n; run -s; cat build/app
run info; run info NAME=other; NAME=env make -s info; run greet; run sub NAME=x; run fails; run -k keep; run nothing; run -q build/a.o; echo text | make -s stdin; run -j4 jobs; run clean
printf 'all:\n        spaces\n' > bad.mk; run -f bad.mk; printf 'a: b\nb: a\n\t@echo circle\n' | make -f - 2>&1; make --version | head -n 1; echo "code $?"
