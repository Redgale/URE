# Files with several names, and times, as commands show them. Prints the same on Linux and in URE.
export LC_ALL=C TZ=UTC
echo one > a; ln a b; mkdir d; ln b d/c; stat -c '%h %n' a b d/c; [ a -ef b ] && echo same; echo two >> d/c; cat a
ln a b 2>/dev/null || echo exists; ln d e 2>/dev/null || echo no folders; ln -f a b && stat -c '%h' b
ls -l a | cut -c1-12; [ "$(ls -i b)" = "$(stat -c "%i %n" b)" ] && echo the same number; ls -i a b | cut -d" " -f1 | uniq | wc -l; find . -type f -links 3 | sort; find . -samefile a | sort; rm a; cat b; stat -c '%h %n' b d/c
sed -i s/one/1/ b; cat b d/c; stat -c '%h %n' b d/c; ln d/c x; mv d D; cat D/c x; rm -r D; cat x; stat -c '%h' x
ln x y; cp x z; [ x -ef z ] || echo a copy; tar cf t.tar x y; mkdir o; tar xf t.tar -C o; stat -c '%h %n' o/x o/y; [ o/x -ef o/y ] && echo linked
cp -a o o2; cat o2/y; ln -s x s; ln s s2; readlink s2; du -s x > /dev/null && echo du
touch -d '2001-02-03 04:05:06' x; stat -c '%x %y' x | cut -c1-19,36-55; touch -a -d '2010-01-01' x; stat -c '%X %Y' x y; touch -m -d '1960-01-01' x; stat -c '%y' x | cut -c1-19
touch -r x n; stat -c '%y' n | cut -c1-19; cp -p x p; stat -c '%y' p | cut -c1-19; cp x q; [ q -nt x ] && echo newer; touch -t 204512312359.30 n; stat -c %Y n; date -r n +%Y
[ x -nt q ] || echo older; mkdir f; touch -d @5 f; stat -c %Y f; mv f g; stat -c %Y g; touch g/x; [ $(stat -c %Y g) -gt 5 ] && echo changed; touch -h -d @9 s; stat -c %Y s; stat -L -c %y s | cut -c1-19
