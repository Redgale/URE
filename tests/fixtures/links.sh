# Symbolic links, and copying, with the usual commands. Prints the same on Linux, in an empty folder.
exec 2>&1
mkdir d; echo hi > d/f; ln -s d/f a; ln -s d b; ln -s nowhere n
for i in a b n; do echo "$i -> $(readlink $i)"; done; cat a b/f; cat n 2> /dev/null || echo "nothing there"
[ -L a ] && [ -e a ] && [ -L n ] && [ ! -e n ] && [ -d b ] && [ -f a ] && echo tests; ls -F; ls b; ls -l | awk 'NR > 1 { print substr($1, 1, 1), $NF }'
echo made > n; cat nowhere; rm nowhere
echo "copies"; cp a c; cp -P a p; ls -F c p; cp -r . ../t; cp -a . ../u; (cd ../t; find . | sort; readlink a b n p); (cd ../u; find . -type l | sort)
echo one > x; echo two > y; cp x y; cat y; mkdir k; echo one > k/1; echo two > k/2; cp -a k k2; cat k2/*; echo 3 > z; mv y z; cat z; cp x x 2> /dev/null || echo "the same file"
[ x -ef k ] || [ ! a -ef d/f ] || echo "a is d/f"
echo "names"; mv p q; readlink q; ln -s other q 2> /dev/null || echo "there is one"; ln -sf other q; readlink q; ln -sfn k b; readlink b; ln -s ../x k/up; cat k/up; realpath --relative-to=. k/up; readlink -f k/up | sed 's/.*\///'
echo "find"; find . -type l | sort; find -L . -type f | sort; find k -newer d -name up
echo "tar"; tar cf ../x.tar .; mkdir ../y; tar xf ../x.tar -C ../y; (cd ../y; find . -type l | sort; readlink b q)
echo "cd"; here=$PWD; cd b; echo "${PWD#$here}"; cd -P .; echo "${PWD#$here}"; cd ..; echo "${PWD#$here}."
echo "gone"; rm b; ls k; ln -s k b; rm -rf b; ls k; ln -s ../d k/d; rm -r k; ls d; ls; ln -s round round; cat round 2> /dev/null || echo round; rm round; [ -L round ] || echo done
