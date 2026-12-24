#!/bin/sh
# new.sh LANG SET REP "NN NN ..."
K=$(cd "$(dirname "$0")" && pwd); W=$K/../work/$1-$2-$3
mkdir -p "$W/src" "$W/tasks"; echo $1 > "$W/.lang"; cp "$K/notes/$1.md" "$W/LANGUAGE.md"
for n in $4; do cp "$K"/../design/tasks/$n-*.md "$W/tasks/"; done
printf '#!/bin/sh\nexec python3 "%s/go.py" "$0" "$@"\n' "$K" > "$W/go"; chmod +x "$W/go"
[ $1 != rust ] || { mkdir -p "$W/rs"; cp -R "$K/rs-target" "$W/rs/target" 2>/dev/null; }
echo "$W"
