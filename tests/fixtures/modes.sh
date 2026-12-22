# Modes, umask and named pipes as commands show them. Prints the same on Linux and in URE.
export LC_ALL=C
m() { stat -c '%A %a %n' "$@"; }
umask; umask 022; echo a > a; mkdir d; m a d
chmod 600 a; m a; chmod u+x,g+r a; m a; chmod -x a; m a; chmod 7755 a; m a; chmod a=r a; m a
if echo b 2>/dev/null >> a; then echo written; else echo refused; fi; cat a
[ -r a ] && echo r; [ -w a ] || echo not w; [ -x a ] || echo not x
chmod 0 a; cat a 2>/dev/null || echo unreadable; [ -r a ] || echo not r; chmod 644 a
ls -l a | cut -c1-10; ls -ld d | cut -c1-10; chmod 711 d; ls -ld d | cut -c1-10
printf '#!/bin/sh\necho ran "$1"\n' > s; chmod +x s; ./s one; chmod 644 s; ./s two 2>/dev/null; echo $?; sh s three; m s
(umask 077; echo x > own; mkdir priv; m own priv; umask); umask; umask -S
mkdir -m 700 m7; m m7; mkdir -p -m 750 q/r; m q q/r
cp s s2; m s2; chmod 755 s; cp s s3; m s3; chmod 4711 s; cp -p s s4; m s4; mv s4 s5; m s5; install -m 640 s t; m t
mkdir tree; echo 1 > tree/f; chmod 600 tree/f; mkdir tree/x; chmod 700 tree/x; cp -r tree copy; m copy/f copy/x; mv copy moved; m moved/f moved/x; chmod -R 755 moved; m moved/f moved/x
tar cf t.tar tree; mkdir out; tar xf t.tar -C out; m out/tree/f out/tree/x
find . -perm 600 | sort; find . -type f -perm -100 | sort
chmod 555 d; touch d/n 2>/dev/null || echo closed; chmod 755 d; touch d/n; rm -f d/n
mkfifo p; ls -l p | cut -c1-10; [ -p p ] && echo pipe; m p; (echo through; echo it) > p & cat p; wait
mkfifo -m 600 p6; m p6; find . -type p | sort; (while read -r l; do echo "got $l"; done < p) & echo one > p; wait; rm p p6; [ -e p ] || echo gone
f=$(mktemp); m $f | cut -c1-14; rm $f
# What a program writes may be started once somebody says so; a copy of a program may be started like the program.
printf '#!/bin/sh\necho hi\n' > n; m n; ./n 2>/dev/null; echo $?; cp n n2; m n2; mv n n3; ./n3 2>/dev/null; echo $?; chmod +x n3; ./n3
echo 'echo bar' > x.sh; (exec ./x.sh) 2>/dev/null; echo $?; ./x.sh 2>/dev/null; echo $?; [ -x x.sh ] || echo not x; chmod +x x.sh; ./x.sh
cp /bin/ls /bin/bash .; m ls bash; ./bash -c 'echo a copy runs'; [ -x /bin/ls ] && echo x; ls -lL /bin/ls | cut -c1-10; find -L /bin/ls -perm -100
