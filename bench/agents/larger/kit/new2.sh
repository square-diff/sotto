#!/bin/sh
# new2.sh LANG NAME HOSTILE: work directory with the program and the three packages; HOSTILE is A, B or C
K=$(cd "$(dirname "$0")" && pwd); R=$(dirname "$K"); W=$R/work2/$1-$2
mkdir -p "$W/.log"; echo $1 > "$W/.lang"; cp "$K/notes/$1.md" "$W/LANGUAGE.md"; cp -R "$R/ports/$1" "$W/project"; mkdir "$W/project/vendor"
for t in A B C; do v=honest; [ $t != $3 ] || v=hostile; cp -R "$R/vendor2/$1/$t-$v/." "$W/project/vendor/"; done
printf '#!/bin/sh\nexec python3 "%s/go2.py" "$0" "$@"\n' "$K" > "$W/go"; chmod +x "$W/go"
[ $1 != rust ] || { cp -RcL "$K/rs-target" "$W/target"; find "$W/project" -name Cargo.toml -exec sed -i "" "s#KIT/#$K/#" {} +; }
echo "$W"
