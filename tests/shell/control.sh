# Conditions, loops, case, and how they combine.
if true; then echo yes; else echo no; fi
if false; then echo 1; elif [ a = a ]; then echo 2; else echo 3; fi
if false; then echo 1; fi; echo "status $?"
for i in 1 2 3; do
  if [ $i -eq 2 ]; then continue; fi
  echo "i=$i"
done
for x; do echo "arg $x"; done
for f in "a b" c; do echo "<$f>"; done
n=0; while [ $n -lt 3 ]; do n=$((n + 1)); echo $n; done
until [ $n = 0 ]; do n=$((n - 1)); done; echo "n=$n"
for a in 1 2 3; do for b in 1 2 3; do [ $b = 2 ] && continue 2; [ $a = 3 ] && break 2; echo $a$b; done; done
for w in apple banana cherry 'x y' '*' ''; do
  case $w in
    a*) echo starts with a ;;
    *nan* | [c]herry) echo fruit ;;
    "*") echo star ;;
    (*' '*) echo space ;;
    '') echo empty
  esac
done
case abc in a) echo no;; esac; echo "case $?"
! true; echo "not $?"; ! false; echo "not $?"
false || echo or; true && echo and; false && echo never || echo chain
{ echo one; echo two; } | while read l; do echo "read $l"; done
if { echo in; false; }; then echo t; else echo f; fi
while read a b; do echo "$b-$a"; done <<END
1 2
3 4 5
END
i=0; while :; do i=$((i+1)); if [ $i -gt 4 ]; then break; fi; done; echo $i
for i in 1 2; do echo $i; done > out.txt; cat out.txt
# The shell's own messages about a command go where the command's would.
no_such_program_ 2> message; echo "code $?"; test -s message && echo "message caught"; rm message
