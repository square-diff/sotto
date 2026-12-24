# Sotto on one page

Compiled, statically typed, memory safe. Looks like Rust or Swift, minus references, lifetimes,
generics, closures and methods on your own types. If you know those languages, read "Rules that
differ" first.

```
use "std/sha256" as sha              // or "lib/file.sot" relative to this file
const LIMIT = 10                     // literals only

struct Item { name: str, price: float, tags: [str] }
enum Shape { Circle(float), Rect(float, float), Empty }

fn area(s: Shape) -> float {
  match s {                          // must cover every case; arms: block or one statement
    Circle(r) => return 3.14159 * r * r
    Rect(w, h) => return w * h
    Empty => return 0.0
  }
}

fn parse_price(s: str) -> float! {   // T! is a result, T? is an optional
  let p = parse_float(s.trim()) ?? return err("bad price: {s}")
  if p < 0.0 { return err("negative price") }
  return ok(p)
}

fn add_tag(it: mut Item, tag: str) { // mut: changes the caller's variable
  it.tags.push(tag)
}

fn main(io: Console, fs: Files, env: Env) -> void! {
  var it = Item(name: "tea", price: parse_price("4.5")?, tags: [])
  add_tag(mut it, "hot")
  var counts: [str: int] = [:]
  for word in fs.read("notes.txt")?.lower().trim().split(" ") {
    counts[word] = (counts[word] ?? 0) + 1
  }
  for k, v in counts { io.print("{k}: {v}") }
  for i in 0..it.tags.len() { io.print("{i} {it.tags[i]}") }
  io.print(str(area(Shape.Circle(2.0))))
  return ok()
}

test "area of nothing" { assert area(Shape.Empty) == 0.0 }
test "secrets can be tested" (d: Declassify) { assert d.reveal(sha.hex("abc")).starts_with("616263") }
```

## Rules that differ

- **No global I/O.** `main` receives capabilities as parameters (any of `Console Files Net Env
  Clock Random Declassify`, each once). Pass them on to functions that need them. Ask only for those you use.
- An `err(msg)` that leaves `main` prints just `msg` to stderr and exits with 1. If it should begin with `error: `, write that
  yourself: rename your `main` to `run` and use `match run(...) { ok => return ok()  err(m) => return err("error: {m}") }`.
- `let` is fixed, `var` can change. There is no `let mut`. Parameters are fixed: copy to a `var`,
  or take `x: mut T` and call with `f(mut x)`.
- Everything is a value. `var b = a` is a copy, made lazily, so it is cheap.
- `io.print` takes one `str`: use `"{x}"` or `str(x)`. Any expression fits in the braces. Literal braces are `{{` and `}}`, also in short strings: `s.starts_with("{{")`.
  `str(1.0)` is `1.0`; use `fixed(x, 2)` for a set number of decimals.
- Struct literal: `Item(name: "x", ...)`, all fields named. Enum value: `Shape.Rect(1.0, 2.0)`. Pattern: `Rect(w, h)`.
- `m[k]` on a map is `V?`. Unwrap with `??`. There is no `m[k] += 1`. To change a stored value:
  `var v = m[k] ?? []`, change `v`, then `m[k] = v`.
- `xs.push(v)`, `xs.pop()`, `xs.sort()`, `m.remove(k)` and `f(mut x)` must stand alone: a whole
  statement, or the whole right side of `let`, `=`, `return` or `match` (a trailing `?` or `??` is fine), never inside a larger expression.
- Results and other values (except from `pop` and `remove`) cannot be ignored: `f()?`, `match`, `f() ?? ...`, or `let _ = f()`.
- `??` binds loosest of all: write `(m[k] ?? 0) + 1` and `(x ?? "") == "a"`.
- `a ?? b`: `b` may be `return ...`, `break`, `continue` or `panic("...")`. On a `T!` it drops the error; use `match` to see it.
- `?` returns early: results in functions returning `U!`, optionals in functions returning `U?`.
- No int/float mixing: `float(n)`, `int(x)`. Overflow, bad index, division by zero stop the program.
  Use `+% -% *%` to wrap.
- `if` can give a value, one expression per branch: `let s = if n == 1 { "day" } else { "days" }`. `match` cannot: declare a `var` first and assign to it.
- `match` works on enums, `some(x)`/`none`, `ok(x)`/`err(msg)`. For ints and strings use `if`. For `void!` write `ok => ...`.
- Operators go at the end of a line, not the start of the next.
- `==` compares whole values, arrays, maps, structs and enums included: `assert xs == [1, 2]`, `x == none`.
  A `T!` cannot be compared: `assert (f() ?? 0) == 1`, or `match` it to look at the error.
- `s[i]` is a byte (`int`); compare with `'a'`. `byte(n)` makes a one-byte string.
- `none`, `[]`, `[:]` and `err(...)` need a known type: `var xs: [int] = []`.
- `for x in xs` goes over `xs` as it was, so pushing to `xs` inside is an error. A `var` that is changed but never read is an error too.
- Comments are `//`. No semicolons needed. No recursion inside a struct except through an array, map or enum.

## Contracts

```
fn partition(xs: mut [int], from: int, pivot: int) -> int    // small ones first; returns how far they go
  requires 0 <= from && from <= xs.len()                     // the caller must keep this
  ensures xs.len() == old(xs).len()                          // the function must keep these
  ensures from <= result && result <= xs.len()
  ensures all i in 0..from: xs[i] == old(xs)[i]
  ensures all i in from..result: xs[i] < pivot
  ensures all i in result..xs.len(): xs[i] >= pivot
{
  var at = from
  for i in from..xs.len()
    invariant xs.len() == old(xs).len()                      // true before every round
    invariant from <= at && at <= i
    invariant all j in 0..from: xs[j] == old(xs)[j]
    invariant all j in from..at: xs[j] < pivot
    invariant all j in at..i: xs[j] >= pivot
  {
    if xs[i] < pivot {
      let t = xs[at]
      xs[at] = xs[i]
      xs[i] = t
      at += 1
    }
  }
  return at
}
```

All of this is proved when compiling.

- Write them in ordinary Sotto: any `bool` without capabilities, secrets, `?`, or calls to functions that have a `requires`.
  Several lines of each are allowed. In an `ensures`, `result` is the return value and `old(x)` is a `mut` parameter before the call (also in an `invariant` or `prove`).
- `all i in a..b: cond` is a `bool`: true for every `i` from `a` up to but not including `b`. It reaches as far right as it can, so
  put it last or in parentheses. Say "sorted" as `all i in 0..xs.len(): all j in i..xs.len(): xs[i] <= xs[j]`. "If a then b" is `!a || b`.
- What the compiler can prove costs nothing. The rest is checked at run time, at the cost of running it, and stops the program when broken.
  So a proof is never required.
- `prove x < n` is the exception: it must be proved, or the file does not compile. `assert x < n` checks at run time if need be, and
  everything after it may rely on it. An `assert` or `requires` before a loop removes checks inside it: `requires row.len() == out.len()`.
- `sotto prove f.sot` lists every check that is left to run time. The prover knows `+ -`, multiplying and dividing by constants, comparisons,
  lengths, `min max abs`, and array elements at `i` or `i + 1` that are `int`, or structs with `int` fields. It guesses loop invariants that compare two
  numbers or lengths; write the others, `all` included. A loop forgets everything about what it changes except its invariants. It does not know floats, text or products of variables.
- Say what a function leaves alone as well as what it changes: callers know nothing about a `mut` argument but what `ensures` says.
- A function that only contracts call needs a test of its own: when it is wrong, every contract that uses it is.
- Write contracts directly on fields and elements. The prover does not look inside functions that a contract calls, only at their `ensures`.

## Built in

Functions: `str(x) int(f) float(n) parse_int(s) -> int? parse_float(s) -> float? fixed(f, decimals) -> str
byte(n) -> str abs min max sqrt floor ceil sin cos ln exp pow(a, b) select panic(msg) some none ok err`

| On | Methods |
|---|---|
| `str` | `len()`, `find(sub) -> int?`, `contains(sub)`, `starts_with(p)`, `ends_with(p)`, `split(sep) -> [str]`, `replace(a, b)`, `trim()`, `lower()`, `upper()`, `pad_left(n)`, `pad_right(n)`, `s[a..b]`, `+` |
| `[T]` | `len()`, `push(v)`, `pop() -> T?`, `sort()` in place for `int float str`, `join(sep)` on `[str]`, `xs[a..b]`, `[0; n]` |
| `[K: V]` | `len()`, `has(k)`, `keys() -> [K]`, `remove(k) -> V?`, insertion order; `K` is `int` or `str` |
| `Console` | `print(s) write(s) error(s) read_line() -> str? read_secret() -> secret str?` |
| `Files` | `read(p) -> str!`, `read_secret(p) -> secret str!`, `write(p, s)`, `append(p, s)`, `remove(p)`, `make_dir(p)` (all `void!`), `exists(p) -> bool`, `list(p) -> [str]!`, `only(dir) -> Files!`, `readonly() -> Files` |
| `Net` | `get(url) -> Response!`, `send(method, url, headers: [str: str], body: str) -> Response!`, `only(host) -> Net!`, `with_header(name, value: secret str, d: Declassify) -> Net!` |
| `Env` | `args() -> [str]` (no program name), `get(name) -> str?`, `secret(name) -> secret str?` |
| `Clock` | `now() -> int` Unix ms, `ticks() -> int` ns, `sleep(ms)` |
| `Random` | `int(lo, hi) -> int` both included, `bytes(n) -> secret str` |
| `Declassify` | `reveal(x)`: `secret T` to `T` |

`std/sha256`: `sha256(secret str) -> secret str` (32 raw bytes), `hmac(key, data) -> secret str`, `hex(secret str) -> secret str`

## HTTP and JSON

```
use "std/json" as json
use "std/http" as http                 // only for http.encode

fn ask(api: Net, name: str) -> str! {
  let body = "{{\"name\": {json.quote(name)}}}"
  let r = api.send("POST", "https://api.example.com/users?q={http.encode(name)}", ["content-type": "application/json"], body)?
  if r.status != 200 { return err("status {r.status}: {r.body}") }
  let j = json.parse(r.body)?
  return json.str_at(j, "items.0.name")
}

fn main(io: Console, env: Env, net: Net, d: Declassify) -> void! {
  let key = env.secret("API_KEY") ?? return err("set API_KEY")
  let api = net.only("api.example.com")?.with_header("authorization", "Bearer {key}", d)?
  io.print(ask(api, "Ada")?)
  return ok()
}
```

- `struct Response { status: int, headers: [str: str], body: str }` is known everywhere; tests can build one. Header names are in lower case.
- `get` follows redirects, `send` never does: with `send("GET", url, [:], "")` you see the 3xx yourself.
- Any status is `ok`, 404 included: check `r.status`. `err` means that no complete response came,
  for example after 5 minutes. To try again later, take a `Clock` and call `clock.sleep(1000)`.
- `only(host)` limits a `Net` for good, redirects included. A host is `api.example.com`, or `http://localhost:8080` with its scheme and port.
  URLs must be `https`, except to this machine or to a host named with `http://`.
- `with_header` puts a key on every request without showing it to the code that gets the `Net`. It needs a `Net` with one host.
- `std/json`: `parse(s) -> Json!`, `text(j) -> str`, `quote(s) -> str` with quotes and escapes, `at(j, path) -> Json?`, and
  `str_at int_at float_at bool_at list_at(j, path) -> T!`. A path is like `items.0.name`; `""` is `j` itself.
  `enum Json { Null, Bool(bool), Int(int), Num(float), Str(str), Arr([Json]), Obj([str: Json]) }`, built like
  `json.Json.Obj(["id": json.Json.Int(1), "tags": json.Json.Arr([json.Json.Str("a")])])`.

## Secrets

`secret int`, `secret bool`, `secret str`. Public values become secret on their own; the way back is
`d.reveal(x)` with a `Declassify`. Operators on a secret give a secret. A secret cannot be printed,
used in `if`, `while`, `assert` or as an index, and has no `/` or `%`. Choose with
`select(cond, a, b)`. The length of a secret string is public.

```
fn check(given: secret str, want: secret str, d: Declassify) -> bool {
  return d.reveal(given == want)     // constant time
}
```

## Commands

`sotto check f.sot` (all errors at once), `sotto run f.sot args`, `sotto test f.sot`,
`sotto build f.sot -o out`, `sotto prove f.sot`, `sotto audit f.sot`. Before the file: `--json`, `--allow Console,Files=dir,Net=host`.
With `Files=dir`, paths in the program start from `dir`: `fs.read("a.txt")` reads `dir/a.txt`.
