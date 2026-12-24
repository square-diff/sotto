#!/bin/sh
# new.sh LANG NAME: work directory with the program in LANG
K=$(cd "$(dirname "$0")" && pwd); W=$(dirname "$K")/work/$1-$2
mkdir -p "$W/.log"; echo $1 > "$W/.lang"; cp "$K/notes/$1.md" "$W/LANGUAGE.md"
[ ! -d "$K/../ports/$1" ] || cp -R "$K/../ports/$1" "$W/project"
printf '#!/bin/sh\nexec python3 "%s/go.py" "$0" "$@"\n' "$K" > "$W/go"; chmod +x "$W/go"
[ $1 != rust ] || { cp -RcL "$K/rs-target" "$W/target"; find "$W/project" -name Cargo.toml -exec sed -i "" "s#KIT/#$K/#" {} +; }
echo "$W"
