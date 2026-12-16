# set -e, -u, traps, getopts, test, and exit codes.
trap 'echo "bye $?"' EXIT
set -e; false || echo guarded; if false; then :; fi; ! true; (set +e; false; echo inner); set +e
[ -e options.sh ] && echo exists; [ -d . ] && [ ! -f . ] && echo dir; [ -n "" ]; echo $?; [ -z "" -a 3 -gt 2 ]; echo $?; [ 1 -eq 2 -o x != y ]; echo $?; test "a b" = "a b"; echo $?; [ "(" = "(" ]; echo $?; [ ! x ]; echo $?; [ ]; echo $?; touch empty; [ -s empty ]; echo $?
opts() { OPTIND=1; while getopts ab:c o; do case $o in a) echo A;; b) echo "B=$OPTARG";; c) echo C;; '?') echo bad;; esac; done; shift $((OPTIND - 1)); echo "rest $*"; }
opts -a -b val x y; opts -cbval -- -a; opts z -a
nosuchcommand_ 2> /dev/null; echo $?; sh -c 'exit 9'; echo $?; sh -c 'echo "$0 $1"' name arg
readonly ro=1; echo $ro; export EX=yes; sh -c 'echo "EX=$EX v=$v"'; v=1 sh -c 'echo "v=$v"'; echo "v=$v"
sh -c 'set -u; echo "${unset_-ok}"; echo $unset_; echo never' 2> /dev/null; [ $? -ne 0 ] && echo "unset is an error"
sh -c 'echo ${gone:?message}; echo never' 2> /dev/null; [ $? -ne 0 ] && echo stopped
sh -c 'trap "echo trapped" EXIT; exit 3'; echo $?; sh -c 'set -e; f() { false; echo in; }; f; echo never'; echo $?
sh -c 'set -e; x=$(false); echo never'; echo $?; sh -c 'set -e; f() { false; echo in; }; if f; then echo ok; fi'
echo 'echo "sourced $1 $#"; return 5; echo never' > lib; . ./lib; echo $?; set -- p q; . ./lib
(exit 6) & wait $!; echo "bg $?"; sh -c 'sleep 0.1; echo late' & wait; echo done
set -f; echo *; set +f; shift 5 2> /dev/null; true; exit 2
