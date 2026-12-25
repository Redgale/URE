# What a script sees of the programs it starts. The same everywhere (tests/browser/children.test.mjs).
d=$(mktemp -d); cd "$d" || exit 1
SHLVL=1 # It depends on who starts this.
say() { printf '%s\n' "$*"; }
# How programs end
true; say "true $?"; /bin/false; say "false $?"
no-such-program 2>/dev/null; say "missing $?"
./none 2>/dev/null; say "no file $?"
: > plain; ./plain 2>/dev/null; say "not allowed $?"
mkdir dir; ./dir 2>/dev/null; say "directory $?"
printf 'echo script $1; exit 7\n' > s; chmod +x s; ./s arg; say "script $?"
printf '#!/no/such/interpreter\n' > bad; chmod +x bad; ./bad 2>/dev/null; say "interpreter $?"
sh -c 'kill -TERM $$' 2>/dev/null; say "killed $?"
# Redirections belong to the child alone
cat < none 2>/dev/null; say "no input $?"
/bin/echo to-file > out; say "file $(cat out)"
/bin/echo more >> out; cat out
{ /bin/echo err >&2; } 2> e; cat e
cat nothing > both 2>&1; say "both $? $(grep -c nothing both)"
/bin/echo lost > /dev/null; /bin/echo lost >&2 2>/dev/null 2>&1 | cat
/bin/echo x > no/such/dir 2>/dev/null; say "no folder $?"
cat <<< "here string"; cat <<X
here $((1+1))
X
exec 5> five; /bin/echo five >&5; exec 5>&-; cat five
/bin/echo closed >&5 2>/dev/null; say "closed $?"
# Variables: assignments before a command, and side effects of its words
A=1; A=2 sh -c 'echo child $A'; say "parent $A"
n=0; /bin/echo $((++n)) > /dev/null; say "n $n"
/bin/echo ${new:=set} > /dev/null; say "new $new"
export E1=one; sh -c 'echo $E1'; E1=two; sh -c 'echo $E1'; unset E1; sh -c 'echo ${E1-unset}'
f=file; /bin/echo $((n+=5)) > "$f$((n+=1))"; ls file*; say "n $n"
# Numbers of processes, and waiting
sh -c 'exit 3' & p=$!; wait $p; say "wait $?"
[ "$(sh -c 'echo $PPID')" != "$$" ] && say "substitution is a child"
sh -c 'echo $PPID' > pp; [ "$(cat pp)" = $$ ] && say "a child knows its parent"
true & a=$!; true & [ $a != $! ] && say "numbers differ"; wait; say "all $?"
all=; for i in 1 2 3; do sh -c "exit $i" & all="$all $!"; done; for j in $all; do wait $j; say "job $?"; done
false | true; say "${PIPESTATUS[@]}"; true | false | sh -c 'exit 4'; say "${PIPESTATUS[@]}"
set -o pipefail; false | true; say "pipefail $?"; set +o pipefail
! true; say "not $?"
# Pipes
printf 'b\na\n' | sort | tr a-z A-Z; seq 1 20000 | head -1; seq 1 3 | while read x; do /bin/echo "r $x"; done
yes | head -2; printf abc | cat - plain | wc -c | tr -d ' '
diff <(printf '1\n2\n') <(printf '1\n3\n') > /dev/null; say "diff $?"
# Traps and signals
trap 'say "got USR1"' USR1; sh -c 'kill -USR1 $PPID'; true; say "after"
trap '' TERM; sh -c 'kill -TERM $$; echo ignored'; trap - TERM
trap 'say int' INT; sh -c 'kill -INT $$'; say "int $?"; trap - INT
(trap 'say "subshell ends"' EXIT; /bin/true); trap 'say "err $?"' ERR; /bin/false; trap - ERR
command_not_found_handle() { say "handle $1"; return 9; }; nothing-here a; say "handled $?"; unset -f command_not_found_handle
(/bin/sleep 3; say "outlived it") & p=$!; /bin/sleep 0.5; kill $p; wait $p 2>/dev/null; say "a waiting shell is killed $?"
(/bin/sleep 3 | /bin/cat; say "outlived it") & p=$!; /bin/sleep 0.5; kill $p; wait $p 2>/dev/null; say "with a pipeline too $?"
# Substitutions
x=$(/bin/echo one two); say "$x $?"; x=$(/bin/false); say "false $?"; x=$(no-such-program 2>/dev/null); say "missing $?"; x=$(./s sub); say "$x $?"
say "$(cat <none 2>/dev/null || echo or)" "$(/bin/echo a; /bin/echo b)" "$(/bin/echo x 2>&1 >/dev/null)" "$(cat < out)" "$(/bin/echo "$(/bin/echo deep)")"
v=val; say "$(expr "X$v" : 'X\(.*\)')" "`/bin/echo "$v" '$v' \$v`" "$(/bin/echo $((n+=1)) ${v#v})" "$(/bin/echo ${#v})"; say "n $n"
w=abc; x=$(/bin/echo $w ${w} * | wc -w | tr -d ' '); [ "$x" -gt 3 ] && say "pattern"; say "$(sh -c 'exit 3')$?"; say "$(seq 1 30000 | tail -1) $(seq 1 30000 | wc -c | tr -d ' ')"
x=$(seq 1 30000); say ${#x}; say "$(sh -c 'echo $SHLVL')" $((SHLVL)) "$(sh -c 'echo $SHLVL' 2>/dev/null)"
true() { echo "a function"; }; say "$(true)"; unset -f true; f() { local r=$(/bin/echo in $1); say "$r"; return 5; }; f here; say "f $?"
x=$(sh -c 'kill -TERM $$' 2>/dev/null); say "killed $?"; x=$(/bin/echo "a  b
c"); say "$x" $x; for i in $(seq 3); do printf "$i "; done; say; case $(uname) in *) say "case";; esac
trap 'say trapped' USR1; x=$(sh -c 'kill -USR1 $PPID; echo sent'); say "$x"; trap - USR1; (/bin/sleep 3 & x=$(/bin/sleep 3); say "outlived it") & p=$!; /bin/sleep 0.5; kill $p; wait $p 2>/dev/null; say "substituting shell is killed $?"
x=$(set -e; /bin/false; echo no); say "$x $?"; set -u; x=$(/bin/echo ${undefined-none}); say "$x"; set +u; exec 7< s; x=$(cat <&7); say "$x"; exec 7<&-
# Limits, masks and the folder
(umask 077; /bin/true; umask); umask 022; (cd /; pwd -P; sh -c pwd); (ulimit -n 50; sh -c 'ulimit -n')
mkfifo pipe; cat pipe & /bin/echo through > pipe; wait
/bin/echo first > pipe & cat < pipe; wait
# Output that Bash holds, and reading its own script on
printf held; /bin/echo " then"; printf 'a\nb\nc\n' | { read x; cat; say "x $x"; }
sh << 'X'
echo one
cat > inner
line for cat
X
cat inner 2>/dev/null
exec 6< <(printf '1\n2\n'); read -u 6 x; cat <&6; say "x $x"; exec 6<&-
hash -r; type -t cat; cat /dev/null; hash | grep -c cat
# The mask for new files, around programs that start in between
umask 077; : > m1; mkdir m2; /bin/true; umask; (umask 027; : > m3; umask); umask 002; touch m4; umask 022; : > m5; ls -ld m1 m2 m3 m4 m5 | cut -c1-10
i=0; while [ $i -lt 40 ]; do /bin/true; i=$((i+1)); done; say "i $i"
x=(1 2 3); /bin/echo "${x[@]}"; unset 'x[1]'; /bin/echo "${x[@]}"; set -- p q; /bin/echo "$@" $#; /bin/true lastarg; say "$_"
(exec /bin/echo replaced; echo never); exec /bin/echo end
