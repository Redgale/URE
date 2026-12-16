# Parameters, splitting, quoting and arithmetic.
set -- one "two words" three
echo "$#" "$1" "$2"; for a in "$@"; do echo "[$a]"; done; for a in $@; do echo "[$a]"; done; for a in "$*"; do echo "[$a]"; done; for a in "x$@y"; do echo "[$a]"; done
IFS=,; echo "$*"; unset IFS; shift; echo "$1 $#"; shift 2; for a in "$@"; do echo none; done; echo "left $#"
unset u; e=; v=value
echo "${u-d1} ${u:-d2} ${e-d3} ${e:-d4} ${v:-d5}" "[${u+s}]" "[${e+s}]" "[${e:+s}]" "[${v:+s}]"
echo ${u:=set}; echo $u; echo "${#v} ${#e}"; echo "${u:-"quoted  word"}" ${nothing:-a  b}
p=/usr/local/lib/file.tar.gz; echo "${p##*/} ${p#*/} ${p%.*} ${p%%.*} ${p%/*}"; q='a*b'; echo "${q%'*b'}" "${q#a\*}"
x="  lead  and trail  "; echo $x; echo "$x"; for a in $x; do echo "<$a>"; done
IFS=:; y=a::b:; for a in $y; do echo "($a)"; done; IFS=' :'; y='a : b  c:'; for a in $y; do echo "($a)"; done; unset IFS
echo $((1 + 2 * 3)) $(((1 + 2) * 3)) $((7 / 2)) $((-7 % 3)) $((1 << 4 | 3)) $((5 > 3 && 2 > 3)) $((0x1f + 010)) $((!0)) $((~5)) $((3 ? 4 : 5))
n=5; echo $((n * 2)) $(($n + 1)) $((n += 3)) $n $((m = 4, m + 1)) 
echo "$(echo "nested $(echo "deep")")" `echo back \`echo tick\``; echo "a$(printf 'x\n\n\n')b"
set -- $(echo 1 2 3); echo $#; z=$(false); echo "status $?"; z=$(exit 7); echo "status $?"
echo 'single $v' "double $v \$v \"q\" \\" esc\ aped; echo ~ | cut -c 1; echo "~"
A=1 B=$A; echo "$A$B"; w="$v"more; echo $w; echo "${v}s"
mkdir g; cd g; touch a.c b.c .h "s p.c"; echo *.c; for f in *.c; do echo "{$f}"; done; echo "*.c" '*'.c; echo [ab].c [!a]*.c nomatch*; cd ..
echo a{b}c $ "$" a$ ; echo "${v%e}" '}' "}"; echo $(echo '*.zzz')
s='$(echo no) `x` $v'; echo "$s"; echo $((  $(echo 4) * 2 ))
