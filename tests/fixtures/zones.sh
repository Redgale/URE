# Time zones in Bash, coreutils and compiled programs, with and without TZ.
if [ -e /usr/lib/wasm32-wasip1 ]; then cc --target=wasm32-linux-musl zones.c -o one; else cc zones.c -o one; fi
cc zones.c -o two
for p in ./one ./two; do echo "$p"; $p; $p here; TZ=Asia/Tokyo $p there; done
for z in '' America/New_York Europe/Berlin EST5EDT XYZ-3:30 Asia/Kathmandu; do
  [ "$z" ] && export TZ=$z
  echo "== $z"; for t in 0 1275250155 1782000000 1797960000 4102444800; do
    printf '%(%F %T %Z %z)T\n' $t; date -d @$t '+%F %T %Z %z'; touch -d @$t f; ls -l --time-style=full-iso f | cut -d' ' -f6-; stat -c %y f
  done
  touch -d '2026-07-01 12:00' f; stat -c %Y f
done
