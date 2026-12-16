# Functions, subshells, redirection and here-documents.
greet() { echo "hello $1 ($#)"; }
greet world; greet a b c; greet
add() { echo $(($1 + $2)); }; echo "sum $(add 2 3)"
fact() { if [ $1 -le 1 ]; then echo 1; else echo $(($1 * $(fact $(($1 - 1))))); fi; }; fact 6
r() { return 3; echo never; }; r; echo "r=$?"; r || echo failed
outer() { local v=in; inner; echo "outer $v"; }; inner() { echo "sees $v"; v=changed; }; v=global; outer; echo $v
(cd /; v=sub; echo "$v"; exit 4); echo "$? $v"; [ "$(pwd)" = / ] && echo moved || echo stayed
x=1; { x=2; }; echo $x; (x=3); echo $x; echo 5 | { read x; echo "got $x"; }; echo $x
echo to file > f; echo more >> f; cat < f; { echo a; echo b >&2; } 2>&1 > g | cat; cat g
echo err >&2 2> /dev/null; ls /nonexistent 2> /dev/null || echo "ls failed"
cat <<A; cat <<'B'; cat <<-C
value $v $(echo cmd) \$v "q"
A
raw $v $(echo cmd) \$v
B
	tabs removed
	C
f() { cat <<X
in function $1
X
}; f arg | tr a-z A-Z
up() { tr a-z A-Z; }; echo pipe | up | cat; echo z | (cat; echo after)
IFS=: read a b c <<Y
1:2:3:4
Y
echo "$a/$b/$c"; echo 'back\slash' | { read -r l; echo "$l"; read l || echo eof; }
k=$(for i in 1 2 3; do echo $i; done | sort -r); echo $k; echo "$k"
eval 'ev=$((1+1)); echo "ev $ev"'; cmd='echo two  words'; $cmd; command echo c; command -v greet
seq 1 5000 | while read n; do last=$n; done; echo "last [$last]"; big=$(seq 1 20000); echo ${#big}
f2() { while read q; do echo "($q)"; done; }; printf '1\n2\n' | f2; echo a | while read q; do (echo "$q$q"); done
