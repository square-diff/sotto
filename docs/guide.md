# Sotto on one page

Compiled, statically typed, memory safe. Looks like Rust or Swift, minus references, lifetimes,
closures and classes. If you know those languages, read "Rules that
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
test "hash" { assert sha.hash("abc").starts_with("ba7816bf") }
```

## Rules that differ

- **No global I/O.** `main` receives capabilities as parameters (any of `Console Files Net Run Env
  Clock Random Declassify`, each once). Pass them on to functions that need them. Ask only for those you use.
- An `err(msg)` that leaves `main` prints just `msg` to stderr and exits with 1. For a prefix, move the work to `run` and use
  `match run(...) { ok => return ok()  err(m) => return err("error: {m}") }`.
- `let` is fixed, `var` can change. There is no `let mut`. Parameters are fixed: copy to a `var`,
  or take `x: mut T` and call with `f(mut x)`.
- Everything is a value. `var b = a` is a copy, made lazily, so it is cheap.
- `io.print` takes one `str`: use `"{x}"` or `str(x)`. Any expression fits in the braces. Literal braces are `{{` and `}}`, also in short strings: `s.starts_with("{{")`.
  In a raw string `r"\d{4}"` every character stands for itself: use it for patterns, and `r#"{"id": 1}"#` for text with quotes. Neither has `{x}` or line breaks.
  Build long text with `out += x`, `out = out + x` or `out = "{out}..."`; none copies `out`. Putting text in front does.
  `str(1.0)` is `1.0`; use `fixed(x, 2)` for a set number of decimals.
- Struct literal: `Item(name: "x", ...)`, all fields named. Enum value: `Shape.Rect(1.0, 2.0)`. Pattern: `Rect(w, h)`.
- `m[k]` on a map is `V?`. Unwrap with `??`. There is no `m[k] += 1`. To change a stored value:
  `var v = m[k] ?? []`, change `v`, then `m[k] = v`. That copies nothing if, in between, `m` is not used and there is no `?`, `return`, or `break` out of the block.
- `xs.push(v)`, `xs.pop()`, `xs.insert(i, v)`, `xs.reverse()`, `xs.sort()`, `xs.sort_by(f)`, `m.remove(k)` and `f(mut x)` must stand alone: a whole
  statement, or the whole right side of `let`, `=`, `return` or `match` (a trailing `?` or `??` is fine), never inside a larger expression.
- Results and other values (except from `pop` and `remove`) cannot be ignored: `f()?`, `match`, `f() ?? ...`, or `let _ = f()`.
- `??` binds loosest of all: write `(m[k] ?? 0) + 1` and `(x ?? "") == "a"`.
- `a ?? b`: `b` may be `return ...`, `break`, `continue` or `panic("...")`. On a `T!` it drops the error; use `match` to see it.
- Tell errors apart by kind, never by their text: `err(why, kind) => if kind == ErrorKind.Missing { ... }`. Kinds: `Missing Denied Exists Invalid
  Timeout Unreachable Other`. Make one with `err("no such user", ErrorKind.Missing)`; without a kind it is `Other`. `?` keeps the kind.
- `?` returns early: results in functions returning `U!`, optionals in functions returning `U?`.
- No int/float mixing: `float(n)`, `int(x)`. Overflow, bad index, division by zero stop the program, and print where and the calls that led there.
  Use `+% -% *%` to wrap.
- `if` and `match` can give a value, one expression per branch: `let s = if n == 1 { "day" } else { "days" }`. In such a `match` an arm can also leave:
  `let n = match parse_line(s) { ok(n) => n  err(why) => return err("line {i}: {why}") }`, or with `break`, `continue` or `panic("...")`. For more than one expression, use a function.
- `match` works on enums, `some(x)`/`none`, `ok(x)`/`err(msg)` or `err(msg, kind)`. For `void!` write `ok => ...`. It also works on ints and strings, with literals or a `const`, and `_` last:
  `match cmd { "add" | "new" => add(args)  "list" => list()  _ => return err("unknown command {cmd}") }`. For ranges, floats and bools use `if`.
- Operators go at the end of a line, not the start of the next.
- `==` compares whole values, arrays, maps, structs and enums included: `assert xs == [1, 2]`, `x == none`.
  A `T!` cannot be compared: `assert (f() ?? 0) == 1`, or `match` it to look at the error.
- `s[i]` is a byte (`int`); compare with `'a'`. `byte(n)` makes a one-byte string.
- `none`, `[]`, `[:]` and `err(...)` need a known type: `var xs: [int] = []`.
- `for x in xs` goes over `xs` as it was, so pushing to `xs` inside is an error. A `var` that is changed but never read is an error too.
- `private` before `fn`, `struct`, `enum`, `const` or a struct field hides it from other modules; the rest is public. Only its own module can make a
  struct with a private field, so give it a function like `fn open(owner: str) -> Account`.
- Methods are functions: `it.add_tag("hot")` is `add_tag(mut it, "hot")`, without the `mut`, and `shape.area()` is `area(shape)`. It works for a struct or enum and the functions
  of the module that defines it which take one first, so `use "lib/bank.sot" as bank` is enough for `account.deposit(5)`. There is nothing to declare. No classes, no inheritance.
- Generic functions: `fn index_of<T>(xs: [T], x: T) -> int?`. The arguments tell what `T` is, or else the type wanted from the call; there is no `f<int>(x)`.
  In the body a `T` can be stored, passed on and compared with `==`, nothing else without an interface: no `<`, no `str(x)`. `T` cannot be or hold a secret, a result, a function or a capability.
- Generic structs: `struct Queue<T> { items: [T] }`, with functions like `fn add<T>(q: mut Queue<T>, x: T)`, called as `q.add(5)`. Write the types in a type, `Queue<int>`, never
  in a call: `Queue(items: [1])`. When the fields do not tell, say it: `var q: Queue<int> = Queue(items: [])`. The same goes for `fn new<T>() -> Queue<T>`. Enums cannot be generic.
- Interfaces say what a generic function needs of `T`: `interface Priced { fn price(x: Self) -> int }`, then `fn total<T: Priced>(xs: [T]) -> int` can call `x.price()`. A type fits if its
  own module has such a function; there is nothing to declare. `Ordered` is built in and asks for `fn before(a: Self, b: Self) -> bool`; `int`, `float` and `str` have it. Write
  `a.before(b)`, as `<` never works on a `T`. An interface is not a type: for different types in one list, use an enum. One interface per `T`, and not on a struct.
- A function is a value by its name: `keep(orders, is_open)` with `fn keep<T>(xs: [T], wanted: fn(T) -> bool) -> [T]`. There are no lambdas or closures:
  to give it more, add a parameter, like `fn keep_with<T, C>(xs: [T], with: C, wanted: fn(T, C) -> bool)`. An optional one is `(fn(int) -> int)?`.
  Functions that are generic, or have a capability, a `mut` parameter or a `requires`, are only called by name. So a function value cannot do I/O.
- Comments are `//`. No semicolons needed. A struct can contain itself only through an array, map or enum.

## Tests

`sotto test f.sot` runs the `test` blocks of the file and of the modules it uses; `sotto test f.sot retries` only those with `retries` in their name. A test can take capabilities, each made for it alone:

```
test "retries once, then saves" (net: Net, clock: Clock, fs: Files) {
  net.reply(err("timeout"))                                    // one reply for each request, in this order
  net.reply(ok(Response(status: 200, headers: [:], body: "Ada")))
  save_name(net, clock, fs) ?? panic("failed")
  assert net.sent()[1].url == "https://api.example.com/me"     // struct Request { method, url, headers, body }
  assert (fs.read("name.txt") ?? "") == "Ada"
}
```

- `Net` never connects, but keeps its rules: `only`, refused URLs, redirects (each takes a reply). A request without a reply fails the test.
- `Run` never starts anything: give `run.reply(ok(Exit(status: 0, output: "main\n", errors: "")))`, and look at `run.started()[0].args`.
- `Files` is an empty directory, removed afterwards. `Clock` moves only by `sleep`, which does not wait. `Console` has no input;
  `io.printed()` is what was printed so far. `Env` is empty until `env.set("NAME", "value")` and `env.set_args(["a", "b"])`.
- `reply`, `sent`, `started`, `printed`, `set` and `set_args` work only directly inside a `test`, not in a function it calls.

A test that takes other types runs 1000 times with values made for it, small ones first and then also extreme ones:

```
test "what is written can be read" (s: str, n: int) {
  if n < 0 || n > 1000 { return }                              // skip values that do not count
  assert (parse_line(write_line(s, n)) ?? panic("unreadable")) == Line(name: s, count: n)
}
```

- Use it for what must hold for every value: reading back what was written, two ways to get the same result, or just calling a function that has
  contracts. When it fails it prints the values: `with s = "a,", n = 3 (case 40 of 1000)`. Put them in an ordinary test too.
- Any type that `==` compares works, structs and enums included, but not a struct with a `private` field of another module. Capabilities can come along, new for each case.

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

- All of the above is proved when compiling. Write contracts in ordinary Sotto: any `bool` without capabilities, secrets, `?`, or calls to functions that have a `requires`.
  In an `ensures`, `result` is the return value and `old(x)` is a `mut` parameter before the call (also in an `invariant` or `prove`).
- `all i in a..b: cond` is a `bool`: true for every `i` from `a` up to but not including `b`. Put it
  last or in parentheses. Say "sorted" as `all i in 0..xs.len(): all j in i..xs.len(): xs[i] <= xs[j]`. "If a then b" is `!a || b`.
- What the compiler can prove costs nothing. The rest is checked at run time and stops the program when broken, so a proof is never required.
  Only `prove x < n` must be proved, or the file does not compile.
- What follows an `assert x < n` may rely on it. An `assert` or `requires` before a loop removes checks inside it: `requires row.len() == out.len()`.
- `sotto prove f.sot` lists every check that is left to run time. The prover knows `+ -`, multiplying and dividing by constants, comparisons,
  lengths, `min max abs`, and array elements at `i` or `i + 1` that are `int`, or structs with `int` fields. It does not know floats, text or products of variables.
  A loop forgets everything about what it changes except its invariants. Those that compare two numbers or lengths are guessed; write the others, `all` included.
- Callers know nothing about a `mut` argument but what `ensures` says, so say what stays the same too.
- Write contracts directly on fields and elements: the prover sees only the `ensures` of a function that a contract calls. Test such functions on their own.

## Built in

Functions: `str(x) int(f) float(n) parse_int(s) -> int? parse_float(s) -> float? fixed(f, decimals) -> str
byte(n) -> str abs min max sqrt floor ceil sin cos ln exp pow(a, b) select panic(msg) some none ok err`

| On | Methods |
|---|---|
| `str` | `len()`, `find(sub) -> int?`, `contains(sub)`, `starts_with(p)`, `ends_with(p)`, `split(sep) -> [str]`, `replace(a, b)`, `trim()`, `lower()`, `upper()`, `pad_left(n)`, `pad_right(n)`, `s[a..b]`, `+` |
| `[T]` | `len()`, `contains(v)`, `push(v)`, `pop() -> T?`, `insert(i, v)`, `reverse()` in place, `sort()` in place for `int float str` and types with a `before` (see `Ordered`), `sort_by(before)` with the name of a `fn before(a: T, b: T) -> bool` (keeps the order of equals), `join(sep)` on `[str]`, `xs[a..b]`, `[0; n]` |
| `[K: V]` | `len()`, `has(k)`, `keys() -> [K]`, `remove(k) -> V?`, insertion order; `K` is `int` or `str` |
| `Console` | `print(s) write(s) error(s) read_line() -> str? read_secret() -> secret str?` |
| `Files` | `read(p) -> str!`, `read_at(p, from, count) -> str!` for a piece, `read_secret(p) -> secret str!`, `write(p, s)`, `append(p, s)`, `rename(from, to)` replacing `to` at once, `remove(p)`, `make_dir(p)`, `remove_dir(p)` if empty (all `void!`), `exists(p) is_file(p) is_dir(p) is_link(p) -> bool`, `size(p) -> int!`, `modified(p) -> int!` Unix ms, `list(p) -> [str]!`, `only(dir) -> Files!`, `readonly() -> Files` |
| `Net` | `get(url) -> Response!`, `send(method, url, headers: [str: str], body: str) -> Response!`, `get_all(urls: [str]) -> [Response!]` and `send_all([Request]) -> [Response!]` for several at once, `only(host) -> Net!`, `none() -> Net` that reaches nothing, `timeout(ms) -> Net`, `with_header(name, value: secret str, d: Declassify) -> Net!` |
| `Run` | `only(program) -> Run!`, `start(args: [str], input: str) -> Exit!`, `with_env(name, value) -> Run!`, `timeout(ms) -> Run`; macOS only |
| `Env` | `args() -> [str]` (no program name), `get(name) -> str?`, `secret(name) -> secret str?`, `only(names: [str]) -> Env` with just those variables and no `args` |
| `Clock` | `now() -> int` Unix ms, `ticks() -> int` ns, `sleep(ms)` |
| `Random` | `int(lo, hi) -> int` both included, `bytes(n) -> secret str` |
| `Declassify` | `reveal(x)`: `secret T` to `T` |

`std/sha256`: `hash(str) -> str` is the hex SHA-256 of public text. For secrets: `sha256(secret str) -> secret str` (32 raw bytes), `hmac(key, data) -> secret str`, `hex(secret str) -> secret str`

`std/base64`: `encode(str) -> str`, `decode(str) -> str!`, `encode_url` without `=`, `decode_url`, `encode_secret(secret str) -> secret str`.

`std/csv`: `parse(s) -> [[str]]!`, `parse_with(s, ';')`, `records(s) -> [[str: str]]!` by the names in the first row, `text(rows) -> str`.

`std/time`, in UTC, with a time as `int` ms like `clock.now()`: `text(ms)` gives `2026-01-31T09:30:00Z`, `day_text(ms)` gives `2026-01-31`, `parse(s) -> int!` reads both,
`day(2026, 1, 31) -> int!`, `date(ms) -> Date` with `year month day hour minute second ms weekday` (1 is Monday), `days_in(year, month)`,
and `SECOND MINUTE HOUR DAY` for sums like `at + 7 * time.DAY`.

`std/regex`: `compile(pattern) -> Regex!`, then `matches(re, s) -> bool` (anywhere; `^...$` for all of it), `find(re, s) -> Match?`, `find_all(re, s) -> [Match]`,
`replace(re, s, "$2 $1") -> str`, `split(re, s) -> [str]`. A `Match` has `start end text groups`; `groups[1]` is the first group, a `str?`.
Write patterns as raw strings: `regex.compile(r"^(\d{4})-(\d\d)$")?`. No lookaround and no `\1`. Compile once, outside the loop.

`std/lines`: goes through a file of any size with little memory. `fs.read(p)?.split("\n")` is fine up to some hundred MB.

```
var log = lines.open("big.log")
while true {
  let line = lines.next(fs, mut log)? ?? break     // next(...) -> str?!, without the line end
  io.print(line)
}
```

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

- `struct Response { status: int, headers: [str: str], body: str }` is known everywhere. Header names are in lower case.
- `get` follows redirects, `send` never does: with `send("GET", url, [:], "")` you see the 3xx yourself.
- For many requests, `get_all` and `send_all` run 10 at a time. The answers are in the order of the requests, each with its own error:
  `for r in net.get_all(urls) { match r { ok(r) => ... err(why, kind) => ... } }`. `Request(method: "POST", url: u, headers: [:], body: b)` has all four fields.
- Any status is `ok`, 404 included: check `r.status`. `err` means that no complete response came,
  for example after 5 minutes, or the `ms` of `net.timeout(ms)`. To try again later, take a `Clock` and call `clock.sleep(1000)`.
- `only(host)` limits a `Net` for good, redirects included. A host is `api.example.com`, or `http://localhost:8080` with its scheme and port.
  URLs must be `https`, except to this machine or to a host named with `http://`.
- Give other modules only what they need: `net.only(host)`, `net.none()`, `env.only(["LANG"])`, `fs.only(dir)`.
- Code from others goes below `vendor/`. It gets no `Files`, `Net`, `Run` or `Env` without such a limit, or the program does not compile. If a package
  needs a file that the user names, split the path: give it `fs.only(dir)?` and the name in it. `fs.in_full()` hands over everything; only do that when no limit can work, and say why in a comment.
- `with_header` puts a key on every request without showing it to the code that gets the `Net`. It needs a `Net` with one host.
- To start a program, name it first: `let git = run.only("git")?`, then `let r = git.start(["status", "--short"], "")?` with
  `r.status`, `r.output` and `r.errors`. Any status is `ok`, so check it. No shell reads the arguments. The program gets no environment
  but `with_env`, needs `Files` in `main` to reach files and `Net` to connect, and only works on macOS.
- `std/json`: `parse(s) -> Json!`, `text(j) -> str`, `quote(s) -> str` with quotes and escapes, `at(j, path) -> Json?`, and
  `str_at int_at float_at bool_at list_at(j, path) -> T!`. A path is like `items.0.name`; `""` is `j` itself.
  `enum Json { Null, Bool(bool), Int(int), Num(float), Str(str), Arr([Json]), Obj([str: Json]) }`, built like
  `json.Json.Obj(["id": json.Json.Int(1), "tags": json.Json.Arr([json.Json.Str("a")])])`. As methods: `j.str_at("items.0.name")?`, `j.text()`.

## Secrets

Read keys and passwords with `env.secret`. `env.get` refuses names with a word like `KEY`, `TOKEN`, `SECRET`, `PASSWORD`, `PASS` or `PAT`
in them (`API_KEY`, `API_KEY_PROD`, but not `API_KEY_FILE`), any name that the program also gives to `env.secret`, and any value that is a URL
with a password. So read `DATABASE_URL` with `env.secret`.

Any type can be `secret`: `secret str` for a key, `secret Order` or `secret [Order]` for data about people. Public values become secret on their own; the way back is
`d.reveal(x)` with a `Declassify`. Operators on a secret give a secret. A secret cannot be printed,
used in `if`, `while`, `assert` or as an index, and has no `/` or `%`. Choose with
`select(cond, a, b)`. The length of a secret string or array is public, so loop over a secret array as usual. Each field of a
secret struct is secret. A secret float, enum, map or optional field can only be stored, passed on or revealed.

Make private records `secret` where they are loaded, and reveal only what each step needs, at the place that needs it.

```
fn check(given: secret str, want: secret str, d: Declassify) -> bool {
  return d.reveal(given == want)     // constant time
}
```

## Commands

`sotto check f.sot` (all type errors at once, or one syntax error for each definition; also warns of unused functions and code that never runs), `sotto fmt f.sot` (indents it), `sotto run f.sot args`, `sotto test f.sot`,
`sotto build f.sot -o out`, `sotto prove f.sot`, `sotto audit f.sot` (what each module is given, addresses in its text, and every use),
`sotto diff old/main.sot new/main.sot` (changed access first, then changed definitions; no git needed),
`sotto merge base.sot ours.sot theirs.sot -o out.sot` (two changes to a file, by definition; the reference shows how `git merge` can use it). Before the file: `--json`, `--allow Console,Files=dir,Net=host,Run=git`.
With `Files=dir`, paths in the program start from `dir`: `fs.read("a.txt")` reads `dir/a.txt`.
