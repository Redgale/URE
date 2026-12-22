# Small things in which shells and their tools differ between systems.
export LC_ALL=C
[[ adog =~ [[=a=]]d[[.o.]]g ]] && echo classes; echo a-b | sed 's/[[.-.]]/+/; s/[[=b=]]/c/'; [[ b =~ ^[[.a.]-c]$ ]] && echo range; [[ x =~ [[.xy.]] ]] 2>/dev/null; echo $?
bash "$(command -v ls)" 2>&1 | sed 's/^.*: //'; bash /bin/sh > /dev/null 2>&1; echo $?
ulimit -c; ulimit -Sc unlimited && ulimit -c; ulimit -c 0; ulimit -Hc; (ulimit -u $((2**31 - 1))) 2> /dev/null; echo $?
mkdir g; cd g; mkdir a b; touch a/aa a/ab b/bb; ln -s a c; shopt -s globstar; echo **; echo **/; echo **/*b; for f in **/; do echo "<$f>"; done; cd ..
mkdir closed; chmod 600 closed; ls -d closed/. 2>/dev/null || echo closed; chmod 700 closed; ls -d closed/.
if [ -e /usr/lib/wasm32-wasip1 ]; then cc --target=wasm32-linux-musl empty.c -o one; else cc empty.c -o one; fi
cc empty.c -o two; ./one; ./two; cat '' 2>&1; ls '' 2>&1; cd '' 2>/dev/null; echo $?
for a in -b -c -d -o -x '' -C; do printf 'ab\377\0' | hexdump $a; head -c 40 /dev/zero | hexdump $a; printf '0123456789abcdefg' > h; hexdump $a h; done
dd if=/dev/zero bs=1M count=3 2>/dev/null | wc -c; dd if=h of=i bs=4 skip=1 count=2 status=none; cat i; echo; printf abcdef | (dd bs=1 count=3 status=none; echo; cat); echo; dd if=h bs=3 2>&1 | head -2
printf 0123456789 > i; printf xy | dd of=i bs=1 seek=4 conv=notrunc status=none; cat i; echo; dd if=h conv=ucase status=none > j; cat j; echo; dd if=h bs=5 count=1 status=none >> j; cat j; echo; dd if=none 2>&1; dd if=h ibs=3 obs=7 2>&1 >/dev/null | head -2
getconf ARG_MAX; /bin/echo "$(head -c 131071 /dev/zero | tr '\0' a)" | wc -c; (/bin/echo "$(head -c 131072 /dev/zero | tr '\0' a)") 2>&1 | sed 's/.*: //'
x=$(head -c 100000 /dev/zero | tr '\0' a); /bin/echo $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x | wc -c; (/bin/echo $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x $x) 2>&1 | sed 's/.*: //'
mkdir t; head -c 5000 /dev/zero > t/5k; head -c 100 /dev/zero > t/100; ls -l t | head -1; ls -s t; ls -lh t | head -1
nice; nice -n 5 nice; nice nice -n 3 nice; nice -n 5 sh -c 'nice; nice -n -2 nice 2>/dev/null; cut -d" " -f18,19 /proc/self/stat'; renice -n 4 $$ > /dev/null; nice
timeout 9 sh -c 'exit 4'; echo $?; timeout .2 sleep 9; echo $?; (timeout -s KILL .2 sleep 9; echo $?; timeout -k .2 .2 sh -c 'trap "" TERM; sleep 9 & wait; wait'; echo $?) 2>/dev/null
timeout 9 sh -c 'sleep 7.25 & exit 3' & t=$!; wait $t; echo $?; kill -KILL -- -$t; echo $?; sleep .2; ps -ef | grep -c ' sleep 7\.25$'
timeout .3 sh -c 'sleep 7.5 & wait'; echo $?; sleep .2; ps -ef | grep -c ' sleep 7\.5$'; timeout 9 sleep 8 & sleep .3; kill $!; wait $!; echo $?; timeout --foreground .2 sleep 9; echo $?
