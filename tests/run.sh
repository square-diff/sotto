#!/bin/sh
# Runs every test program, eight at a time. `tests/run.sh file.sot ...` runs only those.
# SAN=1 builds those in tests/ok and tests/unit with address and undefined-behaviour checks.
# DOUBT=1 keeps the checks that were proved, so a mistake by the prover fails the test.
root=$(cd "$(dirname "$0")/.." && pwd) || exit 1
cd "$root" || exit 1
S=$root/target/release/sotto
D=${DOUBT:+--doubt}
if [ "$1" != --one ]; then
  all=
  [ $# -gt 0 ] || all=1
  [ -z "$all" ] || set -- tests/ok/*.sot tests/unit/*.sot tests/fail/*.sot tests/trap/*.sot std/[!h]*.sot examples/*.sot
  out=$(printf '%s\n' "$@" | xargs -P 8 -n 1 "$root/tests/run.sh" --one)
  [ -z "$out" ] || echo "$out"
  bad=$(echo "$out" | grep -c '^FAIL')
  echo "$(($# - bad)) of $# passed"
  if [ -n "$all" ]; then
    python3 tests/net.py &
    net=$!
    python3 tests/merge.py &
    merge=$!
    python3 tests/programs.py &
    programs=$!
    python3 tests/cli.py || bad=1
    wait $net || bad=1
    wait $merge || bad=1
    wait $programs || bad=1
  fi
  [ "$bad" = 0 ]
  exit
fi

f=$2
T=$(mktemp -d) || exit 1
trap 'rm -rf "$T"' EXIT
fail() { printf 'FAIL %s: %s\n' "$f" "$1"; exit 0; }
case $f in
tests/ok/*)
  if [ -n "$SAN" ]; then
    # The kernel sandbox would block the sanitizer's own setup.
    "$S" emit $D "$f" | sed 's/^  confined = !sandbox_init(/  confined = 1 || !sandbox_init(/' >"$T/p.c" &&
      cc -std=gnu11 -g -O1 -w -fno-strict-aliasing -fbracket-depth=4096 -fsanitize=address,undefined \
        -fno-sanitize-recover=undefined "$T/p.c" -o "$T/p" -lm
  else
    "$S" build $D -o "$T/p" "$f"
  fi 2>"$T/err" || fail "does not compile: $(head -5 "$T/err")"
  mkdir "$T/w"
  (cd "$T/w" && ../p >../out 2>../err </dev/null)
  code=$?
  [ $code = 0 ] || fail "exit $code: $(head -5 "$T/err")"
  cmp -s "$T/out" "${f%.sot}.out" || fail "wrong output: $(diff "$T/out" "${f%.sot}.out" | head -8)"
  ;;
tests/fail/*)
  want=$(sed -n '1s|// error: ||p' "$f")
  "$S" check "$f" >"$T/err" 2>&1 && fail "should not compile ($want)"
  grep -qi "error:.*$want" "$T/err" || fail "expected \"$want\", got: $(head -1 "$T/err")"
  ;;
tests/trap/*)
  want=$(sed -n '1s|// trap: ||p' "$f")
  "$S" run $D "$f" >/dev/null 2>"$T/err" </dev/null
  code=$?
  [ $code = 101 ] || fail "exit $code, wanted 101: $(head -2 "$T/err")"
  grep -qi "^trap:.*$want" "$T/err" || fail "expected \"$want\", got: $(head -2 "$T/err")"
  ;;
tests/unit/*)
  if [ -n "$SAN" ]; then
    # A compiler that adds the checks, for `sotto test` to find first.
    cat >"$T/cc" <<'END'
#!/bin/sh
sed 's/^  confined = !sandbox_init(/  confined = 1 || !sandbox_init(/' |
  exec /usr/bin/cc "$@" -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=undefined
END
    chmod +x "$T/cc"
    PATH=$T:$PATH
  fi
  "$S" test $D "$f" >"$T/out" 2>&1 || fail "$(grep -v '^ok' "$T/out" | head -5)"
  ;;
std/*) "$S" test $D "$f" >"$T/out" 2>&1 || fail "$(grep -v '^ok' "$T/out" | head -5)" ;;
*) "$S" check "$f" 2>"$T/err" || fail "$(head -3 "$T/err")" ;;
esac
