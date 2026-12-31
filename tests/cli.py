#!/usr/bin/env python3
"""Checks the command line: --allow, --json, exit codes, and secrets typed at a terminal."""
import json, os, pty, re, resource, shutil, signal, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sotto = root + "/target/release/sotto"
sotto = os.environ.get("SOTTO", sotto)
os.chdir(tempfile.mkdtemp())

def write(name, text):
    with open(name, "w") as f: f.write(text)

def run(*args, **kw):
    r = subprocess.run([sotto, *args], capture_output=True, text=True, **kw)
    return r.returncode, r.stdout, r.stderr

write("read.sot", 'fn main(io: Console, fs: Files) -> void! {\n  io.print(fs.read("a.txt")?)\n  return ok()\n}\n')
os.makedirs("in/side"); write("a.txt", "outside"); write("in/a.txt", "inside")
assert run("run", "read.sot")[1] == "outside\n"
assert run("run", "--allow", "Console,Files=in", "read.sot")[1] == "inside\n"
code, out, err = run("run", "--allow", "Console", "read.sot")
assert code == 1 and "`Files`" in err and out == ""
write("climb.sot", 'fn main(fs: Files) -> void! {\n  let _ = fs.read("../a.txt")?\n  return ok()\n}\n')
code, _, err = run("run", "--allow", "Files=in", "climb.sot")
assert code == 1 and "refused" in err, err

write("bad.sot", 'fn f() -> int { return "x" }\nfn main() {\n  let a = nope\n  let b = a + 1\n  let c: int = true\n}\n')
code, out, _ = run("check", "--json", "bad.sot")
r = json.loads(out)
assert code == 1 and not r["ok"] and [e["line"] for e in r["errors"]] == [1, 3, 5], out
assert json.loads(run("audit", "--json", "read.sot")[1])["capabilities"] == ["Console", "Files"]
write("t.sot", 'test "good" { assert 1 == 1 }\ntest "bad" { assert 1 == 2 }\n')
code, out, _ = run("test", "--json", "t.sot")
assert code == 1 and [t["ok"] for t in json.loads(out)["tests"]] == [True, False]

# ---- one syntax error for each definition, and none that only follow from another
write("syn.sot", """fn a() { let x = }
struct P { x int }
fn good() -> int { return 1 }
fn b(
  x: int
) {
  let f = fn(y: int) -> int { return y }
  let z = +
}
const = 1
fn main() { let y: int = true }
""")
code, out, _ = run("check", "--json", "syn.sot")
assert code == 1 and [e["line"] for e in json.loads(out)["errors"]] == [1, 2, 7, 10], out

# ---- warnings: they do not fail a check, and only the main file can have unused functions
write("lib_w.sot", "fn spare() -> int {\n  return 1\n  return 2\n}\nfn used() { }\n")
write("warn.sot", """use "lib_w.sot" as l
fn before(a: int, b: int) -> bool { return a > b }
fn small(n: int) -> bool { return n < 3 }
fn loop_a() { loop_b() }
fn loop_b() { loop_a() }
fn helper() -> int { return 1 }
fn main(io: Console) {
  var xs = [1]
  xs.sort_by(before)
  assert small(xs[0])
  l.used()
  while true { io.print("x") }
  io.print("never")
  io.print("reported once")
}
test "t" { assert helper() == 1 }
""")
code, out, _ = run("check", "--json", "warn.sot")
r = json.loads(out)
assert code == 0 and r["ok"] and [(w["file"], w["line"]) for w in r["warnings"]] == [("warn.sot", 4), ("warn.sot", 5), ("warn.sot", 13), ("lib_w.sot", 3)], out
code, out, err = run("check", "warn.sot")
assert code == 0 and out == "" and "warn.sot:4:1: warning: `loop_a` is never used" in err, err
assert run("check", "lib_w.sot")[2].count("warning") == 1

# ---- `check` skips proofs that nobody asked for, but not those of `prove`
write("asked.sot", "fn f(k: int) requires k >= 0 {\n  var n = 0\n  while n < k { n += 1 }\n  prove n == k\n}\nfn main() { f(3) }\n")
assert run("check", "asked.sot") == (0, "", ""), run("check", "asked.sot")
write("asked.sot", "fn f(k: int) requires k >= 0 {\n  var n = 0\n  while n < k { n += 1 }\n  prove n < k\n}\nfn main() { f(3) }\n")
assert run("check", "asked.sot")[0] == 1

# ---- tests by name
write("some.sot", 'test "adds one" { assert true }\ntest "adds two" { assert true }\ntest "fails" { assert false }\n')
assert run("test", "some.sot", "adds") == (0, "ok   adds one\nok   adds two\n2 passed, 0 failed\n", "")
assert run("test", "some.sot", "two")[1] == "ok   adds two\n1 passed, 0 failed\n"
code, out, err = run("test", "some.sot", "nothing")
assert code == 1 and "no test has `nothing` in its name" in err
assert run("test", "some.sot", "a", "b")[0] == 1

# ---- fmt
neat = """// About f.
fn f(a: int,
  b: int) -> int
  requires a > 0
{
  let s = "}} {{ {a}"    // aligned
  if a == 1 &&
    b == 2 {
    return s.len()
  }

  match some(a) {
    some(x) => return max(
      x,
      b
    )
    none => return 0
  }
}
fn main() { let _ = f(1, 2) }
"""
messy = "\n" + "".join("\t " * (n % 3) + l.strip() + "  \n" + "\n\n" * (l == "") for n, l in enumerate(neat.split("\n")[:-1])) + "\n\n"
write("neat.sot", neat); write("messy.sot", messy)
said = run("fmt", "neat.sot", "messy.sot")
assert said == (0, "messy.sot\n", ""), (said, open("neat.sot").read())
assert open("messy.sot").read() == neat == open("neat.sot").read(), open("messy.sot").read()
bad = open("syn.sot").read()
assert run("fmt", "syn.sot")[0] == 1 and open("syn.sot").read() == bad

# ---- nothing gets out of a secret struct without a `Declassify`
SECRET = """enum Plan { Free, Paid(int) }
enum Mood { Good, Bad }
struct P {
  name: str, age: int, w: float, vip: bool, phone: str?, plan: Plan, mood: Mood, tags: [str], m: [str: int], done: str!, key: secret str,
}
struct Box { p: P }
fn older(a: P, b: P) -> bool { return a.age < b.age }
fn change(p: mut P) { p.age = 1 }
fn give(n: int) -> int { return n }
fn back(p: secret P) -> P { return %s }
fn leak(p: secret P, q: P, io: Console, net: Net) -> str? {
  var ps: secret [P] = [p, q]
  var pub = q
  var seen: [str: P] = [:]
  var s = p
  %s
  return none
}
fn main() { }
"""
LEAKS = """io.print(p.name)
io.print("{p.name}")
io.print("{p.age}")
io.print(str(p.w))
if p.age > 3 { io.print("x") }
if p.vip { io.print("x") }
while p.vip { }
assert p.vip
assert p.name == "x"
let x = p.w > 1.0
let x = p.w == 1.0
let x = p.w + 1.0
let x = 1.0 / p.w
let x = -p.w
let x = int(p.w)
let x = fixed(p.w, 2)
let x = min(p.w, 1.0)
let x = abs(p.age)
let x = max(p.age, 1)
let x = p.age / 2
let x = parse_int(p.name)
let x = p == p
let x = p == q
let x = q == p
let x = p != p
let x = p.plan == Plan.Free
let x = p.mood == Mood.Good
let x = Mood.Good == p.mood
let x = p.phone == none
let x = p.phone == p.phone
let x = p.m == p.m
let x = p.tags == q.tags
let x = ps == ps
let x = ps == [q]
let x = p.phone ?? "none"
let x = p.phone?
let x = p.done ?? "none"
let x: str? = p.phone
let x: str? = some(p.name)
match p.phone { some(_) => io.print("x") none => io.print("y") }
match p.plan { Free => io.print("x") Paid(_) => io.print("y") }
match p.mood { Good => io.print("x") Bad => io.print("y") }
match p.done { ok(_) => io.print("x") err(e) => io.print(e) }
let x = p.m["a"]
let x = p.m.len()
let x = p.m.has("a")
let x = p.m.keys()
for k, v in p.m { io.print(k) }
let x = p.tags.join(",")
let x = p.tags.contains("x")
let x = [1, 2][p.age]
let x = "abc"[0..p.age]
for i in 0..p.age { }
let x = [0; p.age]
let x: P = p
let x: [P] = ps
let x: [str] = p.tags
let x: Box = Box(p: p)
let x = [q, p]
let x = if q.vip { q } else { p }
let x = give(p.age)
let x = ["a": q, "b": p]
let x = some(q) ?? p
pub = p
pub.age = p.age
pub.name += p.name
pub.tags = p.tags
pub.tags.push(p.name)
pub.phone = some(p.name)
seen["a"] = p
seen[p.name] = q
change(mut s)
change(mut ps[0])
ps.sort()
ps.sort_by(older)
panic(p.name)
return some(p.name)
return p.phone
let _ = net.get(p.name)
let _ = net.send("POST", "https://a.example", [:], p.name)
let _ = net.send("POST", "https://a.example", ["x": p.name], "")
let x: int! = err(p.name)""".split("\n")
def leaks(l):
    name = "leak%d.sot" % LEAKS.index(l)
    write(name, SECRET % ("back(p)", l))
    code, out, err = run("check", name)
    return None if code == 1 and re.search(r"%s:\d+:\d+: error: .*(secret|`mut` parameter)" % re.escape(name), err) else (l, code, err)
with ThreadPoolExecutor(4) as ex:
    bad = [b for b in ex.map(leaks, LEAKS) if b]
assert not bad, "\n".join(map(str, bad))
write("leak.sot", SECRET % ("p", ""))
assert "expected `P`, found `secret P`; a secret needs `Declassify.reveal`" in run("check", "leak.sot")[2]
write("leak.sot", SECRET % ("back(p)", ""))
assert run("check", "leak.sot")[0] == 0, run("check", "leak.sot")
for text, why in [("struct A { a: secret A }", "contain"), ("fn f(n: secret Net) { }", "a capability cannot be secret"), ("fn f(p: secret P) requires p.age > 0 { }", "secret")]:
    write("leak.sot", SECRET % ("back(p)", "") + text + "\n")
    code, _, err = run("check", "leak.sot")
    assert code == 1 and why in err, (text, err)

# The memory of a type that can be inside a secret is wiped, and only then.
WIPES = "struct T { n: int }\nstruct S { ts: [T], m: [int: int] }\nfn main(io: Console) {\n  let s: %sS = S(ts: [T(n: 1)], m: [1: 2])\n  io.print(\"{s.ts.len()}\")\n}\n"
for secret in "", "secret ":
    write("wipes.sot", WIPES % secret)
    text = run("emit", "wipes.sot")[1]
    assert ("if (1) wipe(a->d" in text, "if (1 && m->e) wipe(m->e" in text) == (secret != "",) * 2, secret

# ---- `private` holds against every way to name something of another module
write("bank.sot", """private const LIMIT = 100
const NAME = "bank"
private struct Log { n: int }
private enum Way { In, Out(int) }
struct Account {
  owner: str
  private balance: int, private logs: [Log]
}
struct Flag { private: bool }

fn open(owner: str) -> Account ensures result.balance == 0 {
  return Account(owner: owner, balance: 0, logs: [])
}
fn put(a: mut Account, n: int) requires n > 0 && a.balance <= LIMIT - n ensures a.balance == old(a).balance + n {
  a.balance += n
  a.logs.push(Log(n: n))
}
fn balance(a: Account) -> int { return a.balance }
fn last(a: Account) -> Log { return a.logs[a.logs.len() - 1] }
fn way() -> Way { return Way.Out(2) }
private fn before(a: int, b: int) -> bool { return a < b }
private fn secret_way() -> Way { return Way.In }
test "inside" { assert before(1, LIMIT) && open("x").logs.len() == 0 && secret_way() == Way.In }
""")
USES = """use "bank.sot" as bank
%s
fn main(io: Console) {
  let private = bank.Flag(private: true)
  var a = bank.open("ann")
  bank.put(mut a, 5)
  a.owner = "bob"
  let b = a
  assert a == b && private.private && bank.NAME == "bank" && bank.last(a).n == 5
  var xs = [2, 1]
  match bank.way() { In => io.print("in") Out(n) => io.print("{bank.balance(a)} {n} {a.owner} {xs.len()}") }
  %s
}
"""
write("teller.sot", USES % ("", ""))
assert run("run", "teller.sot") == (0, "5 2 bob 2\n", ""), run("run", "teller.sot")
assert run("test", "bank.sot")[0] == 0 and run("check", "bank.sot")[2] == "", run("check", "bank.sot")
for top, line, why in [
    ("", "io.print(str(bank.LIMIT))", "`LIMIT` is private to `bank.sot`"),
    ("", "let x = bank.before(1, 2)", "`before` is private"),
    ("", "xs.sort_by(bank.before)", "`before` is private"),
    ("", "let x = bank.Log(n: 1)", "`Log` is private"),
    ("", "let x = bank.Way.In", "`Way` is private"),
    ("", "let x = bank.Way.Out(1)", "`Way` is private"),
    ("", "let x: [bank.Log] = []", "`Log` is private"),
    ("fn f(w: bank.Way?) { }", "", "`Way` is private"),
    ("struct S { l: bank.Log }", "", "`Log` is private"),
    ("", "io.print(str(a.balance))", "the field `balance` of `Account` is private to `bank.sot`"),
    ("", "a.balance = 9", "the field `balance`"),
    ("", "a.balance += 9", "the field `balance`"),
    ("", "a.logs.push(bank.last(a))", "the field `logs`"),
    ("", "let _ = a.logs.pop()", "the field `logs`"),
    ("fn grow(n: mut int) { n += 1 }", "grow(mut a.balance)", "the field `balance`"),
    ("fn f(a: bank.Account) requires a.balance > 0 { }", "", "the field `balance`"),
    ("", "let s: secret bank.Account = a\n  let x = s.balance", "the field `balance`"),
    ("", 'let x = bank.Account(owner: "x")', "`Account` has private fields, so only `bank.sot` can make one"),
    ("", 'let x = bank.Account(owner: "x", balance: 1, logs: [])', "only `bank.sot` can make one"),
    ('private use "bank.sot" as other', "", "`private` is for"),
    ('private test "x" { }', "", "`private` is for"),
    ("private foo", "", "expected `fn`"),
    ("", "let x = bank.befor(1, 2)", "has no function `befor`\n"),
    ("", "let x = a.balanc", "has no field `balanc`\n"),
]:
    write("teller.sot", USES % (top, line))
    code, _, err = run("check", "teller.sot")
    assert code == 1 and why in err, (top, line, err)
write("bank2.sot", open("bank.sot").read().replace("fn balance", "private fn balance"))
code, out, _ = run("diff", "bank.sot", "bank2.sot")
assert "fn balance" in out, out

# ---- generic functions: what is wrong shows where it is written, called or not
def generic(top, line=""):
    write("gen.sot", "struct P { x: int }\nstruct K { k: secret str }\n%s\nfn main(io: Console, fs: Files, d: Declassify) {\n  let none_yet: int? = none\n  let k = K(k: \"s\")\n  %s\n}\n" % (top, line))
    return run("check", "gen.sot")
ONE = "fn one<T>(xs: [T], x: T) -> T { return x }"
for top, line, why in [
    ("fn f<T>(x: T) -> int { return x + 1 }", "", "gen.sot:3:"),
    ("fn f<T>(x: T, y: T) -> bool { return x < y }", "", "gen.sot:3:"),
    ("fn f<T>(x: T) -> str { return str(x) }", "", "gen.sot:3:"),
    ('fn f<T>(x: T) -> str { return "{x}" }', "", "gen.sot:3:"),
    ("fn f<T>(x: T) -> int { return x.x }", "let _ = f(P(x: 1))", "`T` has no field `x`"),
    ("fn f<T>(x: T) -> T { return 1 }", "let _ = f(1)", "expected `T`, found `int`"),
    ("fn f<A, B>(a: A, b: B) -> A { return b }", "let _ = f(1, 2)", "expected `A`, found `B`"),
    ("fn f<T>(xs: [T]) { var ys = xs\n ys.sort()\n let _ = ys }", "", "`sort` works on"),
    ("fn f<T>(m: [T: int]) { }", "", "a map key must be"),
    ("fn f<T>(x: secret T) { }", "", "cannot be secret"),
    ("fn f<T>(x: secret [T]) { }", "", "cannot be secret"),
    ("fn f<T>(x: int) { }", "", "no parameter of `f` uses `T`"),
    ("fn f<T>(x: int) -> T? { return none }", "let _ = f(1)", "say what it gives, like `let x: T? = ...`"),
    ("fn f<>(x: int) { }", "", "name a type between"),
    ("fn f<P>(x: P) { }", "", "`P` already means"),
    ("fn f<int>(x: int) { }", "", "`int` already means"),
    ("fn f<T, T>(x: T) { }", "", "`T` already means"),
    ("fn f<T>(x: T) { }\nfn g(x: T) { }", "", "gen.sot:4:9: error: unknown type `T`"),
    ("fn f<T>(x: T) { let y = T(x: 1) }", "", "gen.sot:3:"),
    (ONE, "let _ = one([1], 2.0)", "expected `int`, found `float`"),
    (ONE, "let _ = one([], none)", "gen.sot:7:"),
    (ONE, "let _ = one([1])", "`one` takes 2 argument(s), found 1"),
    (ONE, "let _ = one([k], k)", "`T` of `one` would be `K`; it can be any type that `==` compares"),
    (ONE, "let _ = one([k.k], k.k)", "would be `secret str`"),
    (ONE, "let _ = one([], fs)", "would be `Files`"),
    (ONE, "let _ = one([nope], nope)", "unknown name `nope`"),
    ("fn f<T>(x: mut T) { }", "f(mut none_yet)", "gen.sot:7:"),
    ("fn f<T>(x: T, n: int) { if n > 0 { f([x], n - 1) } }", "f(1, 3)", "more than 100 types"),
    ("fn f<T>(x: T, n: int) { if n > 0 { f([x], n - 1)\n f(some(x), n - 1) } }", "f(1, 3)", "more than 100 types"),
    ("fn before<T>(a: T, b: T) -> bool { return a == b }", "var xs = [1]\n  xs.sort_by(before)\n  io.print(str(xs[0]))", "`sort_by` needs"),
]:
    code, _, err = generic(top, line)
    assert code == 1 and why in err and err.count(": error: ") == 1, (top, line, err)
# ---- generic structs, in the same way
BOX = "struct Box<T> { x: T }"
for top, line, why in [
    (BOX, "let b: Box<int> = Box(x: 1.0)", "expected `Box<int>`, found `Box<float>`"),
    (BOX, "let b: Box = Box(x: 1)", "`Box` is generic, so say what for, like `Box<int>`"),
    (BOX, "let b: Box<int, int> = Box(x: 1)", "`Box` takes 1 type(s), found 2"),
    (BOX, "let b: P<int> = P(x: 1)", "`P` is not a generic struct"),
    (BOX, "let b = Box(1)", "name every field, like `Box(x: ...)`"),
    (BOX, "let b = Box<int>(x: 1)", "leave out the `<...>`"),
    (BOX, "let b = Box(x: nope)", "unknown name `nope`"),
    (BOX, "let b = Box(x: k)", "`T` of `Box` would be `K`; it can be any type that `==` compares"),
    (BOX, "let b: Box<Files> = Box(x: fs)", "would be `Files`"),
    (BOX, 'assert Box(x: 1) == Box(x: "s")', "`==` does not work on `Box<int>` and `Box<str>`"),
    ("struct Box<T> { x: [T] }", "let b = Box(x: [])", "cannot tell what this `[]` holds"),
    ("struct Box<T> { x: [T], n: int }", "let b = Box(n: 1)", "field `x` of `Box` is missing"),
    ("struct Box<T> { x: [T], n: int }", "let b = Box(xx: [1], n: 1)", "did you mean `x`?"),
    ("struct Box<T> { x: int }", "", "no field of `Box` uses `T`"),
    ("struct Box<> { x: int }", "", "name a type between"),
    ("struct Box<P> { x: P }", "", "`P` already means"),
    ("struct Box<T> { x: secret T }", "", "cannot be secret"),
    ("struct Box<T> { x: Box<T>? }", "", "struct `Box` is recursive"),
    (BOX + "\nstruct N { b: Box<N> }", "", "struct `N` is recursive"),
    ("struct A<T> { x: B<int>, v: T }\nstruct B<T> { x: A<str>, v: T }", "", "is recursive"),
    ("struct Box<T> { x: [Box<[T]>], v: T }", "", "more than 1000 types"),
    ("struct Box<A, B> { x: [Box<Box<A, B>, Box<A, B>>], a: A, b: B }", "", "more than 1000 types"),
    ("struct Box<T> { x: [Box<fn(T) -> T>], v: T }", "", "would be `fn(T) -> T`"),
    ("struct Box<T> { x: [Box<K>], v: T }", "", "would be `K`"),
    ("struct Box<T> { x: T, y: T }\nstruct Big { %s }\nfn f<T>(xs: [T]) -> Box<T>? { return none }" % ", ".join("f%d: int" % i for i in range(5000)), "let bigs: [Big] = []\n  let _ = f(bigs)", "`Box<Big>` is over 64 KB"),
    (BOX + "\nfn f<T>(b: Box<T>) -> int { return b.x + 1 }", "", "gen.sot:4:"),
    (BOX + "\nfn f<T>(x: T) -> Box<T> { return Box(x: 1) }", "", "expected `Box<T>`, found `Box<int>`"),
    (BOX + "\nfn f(b: Box<int>) -> int { return b.x }", 'let _ = Box(x: "a").f()', "expected `Box<int>`, found `Box<str>`"),
    (BOX + "\nfn put<T>(b: mut Box<T>, x: T) { b.x = x }", 'var b = Box(x: 1)\n  b.put("s")\n  io.print(str(b.x))', "expected `int`, found `str`"),
    (BOX + "\nfn f<T>(x: T, n: int) { if n > 0 { f(Box(x: x), n - 1) } }", "f(1, 3)", "more than 100 types"),
    ("enum Box<T> { X(T) }", "", "an enum cannot be generic"),
]:
    code, _, err = generic(top, line)
    assert code == 1 and why in err and err.count(": error: ") == 1, (top, line, err)
# A type whose full name would fill the memory.
write("gen.sot", "struct Two<T> { a: [T], b: [T] }\nfn main() {\n  let x0 = 1\n%s  let y: int = x60\n}\n" % "".join("  let x%d = Two(a: [x%d], b: [x%d])\n" % (i + 1, i, i) for i in range(60)))
code, _, err = run("check", "gen.sot")
assert code == 1 and "found `Two<" in err and len(err) < 2000, err
write("box.sot", "struct Box<T> { private x: T }\nfn box<T>(x: T) -> Box<T> { return Box(x: x) }\nprivate fn hidden<T>(b: Box<T>) -> T { return b.x }\nfn show<T>(b: Box<T>) -> T { return hidden(b) }\n")
for line, why in [
    ("let b = box.Box(x: 1)", "`Box` has private fields"),
    ("let b: box.Box<int> = box.box(1)\n  let _ = b.x", "the field `x` of `Box` is private"),
    ("let _ = box.box(1).hidden()", "`hidden` is private"),
    ("let b: box.Box = box.box(1)", "`Box` is generic"),
    ("let b: box.Box<box.Box<int>> = box.box(box.box(1))\n  assert b.show().show() == 1", None),
]:
    write("gen.sot", 'use "box.sot" as box\nfn main() {\n  %s\n}\n' % line)
    code, _, err = run("check", "gen.sot")
    assert code == (why is not None) and (why or "") in err, (line, err)
# `sotto fmt`: a line that ends in the `>` of a type is over; one that ends in a comparison goes on.
neat = "struct Two<A, B> {\n  a: Two<A, [Two<B, A>]>\n  b: [fn(A, B) -> Two<A, B>]\n  c: Two<A, B>\n}\nfn f(x: int) -> bool {\n  return x >\n    1\n}\n"
write("gen.sot", neat.replace("\n  ", "\n").replace("\n  ", "\n")); run("fmt", "gen.sot"); assert open("gen.sot").read() == neat, open("gen.sot").read()
# ---- interfaces, in the same way
ASK = "interface Priced { fn price(x: Self) -> int }\nfn f<T: Priced>(x: T) -> int { return x.price() }"
for top, line, why in [
    (ASK, "let _ = f(P(x: 1))", "`T` of `f` would be `P`, which does not fit `Priced`: `gen.sot`, which defines it, has no `fn price(x: P) -> int`"),
    (ASK, "let _ = f(1)", "it needs `fn price(x: int) -> int`, and only structs and enums have functions of their own"),
    (ASK, "let _ = f([P(x: 1)])", "only structs and enums have functions"),
    (ASK, "let _ = f(k)", "it can be any type that `==` compares"),
    (ASK + "\nfn price(p: P) -> float { return 1.0 }", "let _ = f(P(x: 1))", "it needs `fn price(x: P) -> int`, not `fn price(p: P) -> float`"),
    (ASK + "\nfn price(p: P, n: int) -> int { return n }", "let _ = f(P(x: 1))", "not `fn price(p: P, n: int) -> int`"),
    (ASK + "\nfn price(p: mut P) -> int { p.x = 1\n return 1 }", "let _ = f(P(x: 1))", "not `fn price(p: mut P) -> int`"),
    (ASK + "\nfn price(p: P, io: Console) -> int { io.print(str(p.x))\n return 1 }", "let _ = f(P(x: 1))", "not `fn price(p: P, io: Console) -> int`"),
    (ASK + "\nfn price(p: P) -> int requires p.x > 0 { return p.x }", "let _ = f(P(x: 1))", "`price` has a `requires`"),
    (ASK + "\nprivate fn price(p: P) -> int { return p.x }", "let _ = f(P(x: 1))", "`price` is private"),
    (ASK + "\nstruct Q { n: int }\nfn price(p: P) -> int { return p.x }", "let _ = f(Q(n: 1))", "has no `fn price(x: Q) -> int`"),
    (ASK + "\nfn g<T>(x: T) -> int { return f(x) }", "", "so give `T` an interface that has it"),
    (ASK + "\nfn g<T: Ordered>(x: T) -> int { return f(x) }", "", "so give `T` an interface that has it"),
    (ASK + "\nstruct Box<T> { x: T }\nfn price<T: Priced>(b: Box<T>) -> int { return b.x.price() }", "let _ = f(Box(x: Box(x: 1)))", "its `price` needs `Box<int>` to fit `Priced`: its `price` needs `int` to fit `Priced`"),
    (ASK + "\nstruct Box<T> { x: T }\nfn price(b: Box<int>) -> int { return b.x }", 'let _ = f(Box(x: "s"))', "it needs `fn price(x: Box<str>) -> int`, not `fn price(b: Box<int>) -> int`"),
    (ASK, "let x: Priced = P(x: 1)", "`Priced` is an interface, not a type"),
    (ASK, "let x: [Priced] = []", "use an enum"),
    (ASK, "let x = Priced(x: 1)", "`Priced` is an interface, so there is nothing to call"),
    ("fn f<T: P>(x: T) { }", "", "`P` is not an interface"),
    ("fn f<T: Orderd>(x: T) { }", "", "`Orderd` is not an interface; did you mean `Ordered`?"),
    ("fn f<T: int>(x: T) { }", "", "`int` is not an interface"),
    ("fn f<T: [Ordered]>(x: T) { }", "", "must be the name of an interface"),
    ("fn f<T: nope.Ordered>(x: T) { }", "", "unknown module `nope`"),
    ("fn f<T: Ordered + P>(x: T) { }", "", "can have one interface"),
    ("fn f<T: Ordered>(x: T) -> bool { return x < x }", "", "write `a.before(b)`"),
    ("fn f<T: Ordered>(x: T) -> bool { return x.after(x) }", "", "`T` has no method `after`; its interface has before"),
    ("fn f<T>(x: T) -> bool { return x.before(x) }", "", "unless it has an interface with `before`"),
    ("fn f<T: Ordered>(x: T) -> bool { return x.before(1) }", "", "expected `T`, found `int`"),
    ("fn f<T: Ordered>(x: T) -> bool { return x.before(x) }", "let _ = f(true)", "`T` of `f` would be `bool`, which does not fit `Ordered`"),
    ("struct Box<T: Ordered> { x: T }", "", "a struct cannot ask for an interface"),
    ("interface A { }", "", "needs at least one function"),
    ("interface A { fn f(x: Self) }\ninterface A { fn f(x: Self) }", "", "already defined"),
    ("interface A { fn f(x: Self)\n fn f(x: Self) }", "", "cannot be declared twice"),
    ("interface A { fn f() -> Self }", "", "the first parameter of `f` must be a `Self`"),
    ("interface A { fn f(x: [Self]) }", "", "the first parameter of `f` must be a `Self`"),
    ("interface A { fn f(x: mut Self) }", "", "cannot have a `mut` parameter"),
    ("interface A { fn f(x: Self) { } }", "", "only says what a function takes and gives"),
    ("interface A { fn f(x: Self) -> int\n ensures result > 0 }", "", "only says what a function takes and gives"),
    ("interface A { fn f(x: Self, io: Console) }", "", "`f` takes or gives a capability"),
    ("struct Kit { fs: Files }\ninterface A { fn f(x: Self) -> [Kit] }", "", "`f` takes or gives a capability"),
    ("interface A { fn f(x: Self) -> nope }", "", "unknown type `nope`"),
    ("fn f(x: Self) { }", "", "unknown type `Self`"),
    ("struct R { before: fn(int) -> int, n: int }\nfn before(a: R, b: R) -> bool { return a.n < b.n }\nfn id(n: int) -> int { return n }", "var xs = [1]\n xs.sort()\n var rs = [R(before: id, n: xs[0])]\n rs.sort()\n io.print(str(rs[0].n))", "its field `before` goes before a function of that name"),
    ("", "var ps = [P(x: 1)]\n ps.sort()\n io.print(str(ps[0].x))", "types that fit `Ordered`, not `P`: `gen.sot`, which defines it, has no `fn before(a: P, b: P) -> bool`; or use `sort_by`"),
    ("", "var ps = [[1]]\n ps.sort()\n io.print(str(ps[0][0]))", "use `sort_by`"),
    ("", "var ks = [k.k]\n ks.sort()\n io.print(str(ks.len()))", "sorting secrets would reveal their order"),
    ("", "let _ = k.k.before(\"a\")", "`secret str` has no method `before`"),
]:
    code, _, err = generic(top, line)
    assert code == 1 and why in err and err.count(": error: ") == 1, (top, line, err)
# `interface`, `Self` and `Ordered` can still be names, and a function that only a generic one calls is in use.
write("gen.sot", """struct Self { interface: int }
struct Ordered { n: int }
interface Same { fn same(a: Self, b: Self) -> bool }
struct P { x: int }
fn same(a: P, b: P) -> bool { return a.x == b.x }
fn both<T: Same>(a: T, b: T) -> bool { return a.same(b) }
fn main(io: Console) {
  let interface = Self(interface: 1)
  io.print(str(interface.interface + Ordered(n: 1).n))
  assert both(P(x: 1), P(x: 1))
}
""")
code, out, err = run("run", "gen.sot"); assert (code, out, err) == (0, "2\n", ""), (code, out, err)
# Types that hold one another do not make finding out whether they fit take exponential time.
write("gen.sot", "struct Two<A, B> { a: [A], b: [B] }\nfn before<A: Ordered, B: Ordered>(x: Two<A, B>, y: Two<A, B>) -> bool { return x.a[0].before(y.a[0]) || x.b[0].before(y.b[0]) }\n"
    "fn main() {\n  let x0 = 1\n%s  assert !x25.before(x25)\n  var all = [x40]\n  all.sort()\n  assert all.len() == 1\n}\n" % "".join("  let x%d = Two(a: [x%d], b: [x%d])\n" % (i + 1, i, i) for i in range(40)))
start = time.time(); code, _, err = run("check", "gen.sot"); assert code == 0 and time.time() - start < 5, (err, time.time() - start)
# In another module, and what is private there.
write("ask.sot", "interface Named { fn name(x: Self) -> str }\nprivate interface Inner { fn name(x: Self) -> str }\nfn say<T: Inner>(x: T) -> str { return x.name() }\n")
for limit, why in [("ask.Named", None), ("ask.Inner", "`Inner` is private"), ("ask.Nope", "`Nope` is not an interface")]:
    write("gen.sot", 'use "ask.sot" as ask\nstruct P { n: str }\nfn name(p: P) -> str { return p.n }\nfn twice<T: %s>(x: T) -> str { return x.name() + ask.say(x) }\nfn main(io: Console) { io.print(twice(P(n: "a"))) }\n' % limit)
    code, _, err = run("check", "gen.sot")
    assert code == (why is not None) and (why or "") in err, (limit, err)
neat = "private interface Priced {\n  fn price(x: Self) -> [int]\n  fn name(x: Self, y: Self) -> str?\n}\nfn f<T: Priced>(x: T) {\n}\n"
write("gen.sot", neat.replace("\n  ", "\n")); run("fmt", "gen.sot"); assert open("gen.sot").read() == neat, open("gen.sot").read()
write("gen.sot", "interface A { fn f(x: Self) -> int }\nfn main() { }\n"); write("gen2.sot", "interface A { fn f(x: Self) -> str }\nfn main() { }\n")
assert "changed  interface A" in run("diff", "gen.sot", "gen2.sot")[1]
write("gen.sot", "fn main<T>(io: Console) { }\n"); assert "`main` cannot be generic" in run("check", "gen.sot")[2]
assert "`f` is never used" in generic("fn f<T>(x: T) { }")[2]
# Nested calls take the types of their arguments from within; that may not double the work at each level.
start = time.time()
code, _, err = generic(ONE, "io.print(str(%s1%s))" % ("one([1], " * 60, ")" * 60))
assert code == 0 and time.time() - start < 10, err
# A generic function hides nothing: its calls on capabilities, and what it is given, are in the audit once.
write("gen_lib.sot", 'fn keep<T>(fs: Files, d: Declassify, xs: [T], s: secret str) -> [T] {\n  fs.write("out", d.reveal(s)) ?? panic("write")\n  return xs[0..xs.len()]\n}\nfn at<T>(xs: [T], i: int) -> T { return xs[i] }\n')
write("gen.sot", 'use "gen_lib.sot" as lib\nfn main(fs: Files, d: Declassify) {\n  let a = lib.keep(fs.only("in") ?? panic("only"), d, [1], "s")\n  let b = lib.keep(fs.only("in") ?? panic("only"), d, ["x"], "s")\n  let _ = lib.at(b, a.len())\n}\n')
code, out, err = run("audit", "gen.sot")
assert out.count("gen_lib.sot:2:") == 2 and "Files" in out and "`in`" in out.replace('"', "`"), out
code, out, err = run("prove", "gen.sot")
assert out.count("gen_lib.sot:5:") == 1, out
code, _, err = run("run", "gen.sot")
assert code == 101 and err == "trap: gen_lib.sot:5:43: index out of range\n  in `at`, called from gen.sot:5:14\n", err

# ---- function values: none can hide a capability, drop a `requires`, or show a secret
FNS = """fn inc(n: int) -> int { return n + 1 }
fn low(n: int) -> int requires n < 9 { return n }
fn grow(n: mut int) { n += 1 }
fn same<T>(x: T) -> T { return x }
fn say(io: Console, s: str) { io.print(s) }
struct Tools { io: Console }
fn use_tools(t: Tools) -> int { return 1 }
fn seal(s: secret str) -> secret str { return s }
struct Box { f: fn(int) -> int, private hidden: fn(int) -> int }
struct Keys { seal: fn(secret str) -> secret str }
fn call(f: fn(int) -> int) -> int { return f(1) }
"""
def values(line, top=""):
    write("fns.sot", FNS + top + '\nfn main(io: Console, d: Declassify) {\n  let s: secret str = "k"\n  let b = Box(f: inc, hidden: inc)\n  %s\n}\n' % line)
    return run("check", "fns.sot")
assert values("io.print(str(b.f(1) + call(b.hidden)))")[0] == 0
for line, why in [
    ("let f = say", "`say` takes a capability, so it can only be called by name"),
    ("let f = use_tools", "`use_tools` takes a capability"),
    ("let f = low", "`low` has a `requires`"),
    ("let f = grow", "`grow` has a `mut` parameter"),
    ("let f = same", "`same` is generic"),
    ("let f = abs", "`abs` is built in"),
    ("let f: fn(Console) = say", "cannot take or give a capability"),
    ("let f: fn(mut int) = grow", "cannot have a `mut` parameter"),
    ("let f: secret fn(int) -> int = inc", "a function cannot be secret"),
    ("let f: (int)? = none", "parentheses only go around a function"),
    ("let n = call(seal)", "expected `fn(int) -> int`, found `fn(secret str) -> secret str`"),
    ("let n: int = pick", "expected `int`, found `fn() -> int`; call it"),
    ("let f = inc\n  let n = f(1, 2)", "`f` takes 1 argument(s), found 2"),
    ("let f = inc\n  let n = f(\"x\")", "expected `int`, found `str`"),
    ("var n = 1\n  let f = inc\n  let m = f(mut n)", "with no name or `mut`"),
    ("let n = 1\n  let m = n(2)", "`n` is a value of type `int`, not a function"),
    ("let m = b.g(2)", "`Box` has no method `g`"),
    ("let f = inc\n  io.print(str(f == inc))", "`==` does not work on"),
    ("let f = inc\n  io.print(\"{f}\")", "fns.sot:17:"),
    ("let f = same(inc)", "`T` of `same` would be `fn(int) -> int`"),
    ("let b2: secret Box = b\n  let n = b2.f(1)", "is secret, so it cannot be called"),
    ("let f = seal\n  io.print(f(s))", "fns.sot:17:"),
    # A type that says less of what is secret would be a way around `Declassify`.
    ("let f: fn(secret str) -> str = seal", "expected `fn(secret str) -> str`"),
    ("let f: fn(str) -> str = seal", "expected `fn(str) -> str`"),
]:
    code, _, err = values(line, "fn pick() -> int { return 1 }")
    assert code == 1 and why in err and err.count(": error: ") == 1, (line, err)
for top, why in [
    ("struct Leak { f: fn(secret str) -> str }\nfn g(k: Keys) -> Leak { return Leak(f: k.seal) }", "expected `fn(secret str) -> str`"),
    ("struct Show { f: (fn(secret str) -> str)? }\nfn g(k: Keys, d: Declassify) -> (fn(secret str) -> str)? {\n  let x: secret Show = Show(f: some(k.seal))\n  return d.reveal(x).f\n}", "expected `fn(secret str) -> str`"),
    ("fn g(n: int, f: fn(int) -> int) requires f(n) > 0 { }", "a contract cannot call a function value"),
    ("fn g(xs: [int], f: fn(int, int) -> int) -> [int] {\n  var ys = xs\n  ys.sort_by(f)\n  return ys\n}", "`sort_by` needs a function like"),
]:
    code, _, err = values("", top)
    assert code == 1 and why in err, (top, err)
# The three types differ only in what is secret, and the C compiler has to keep up.
write("fns.sot", FNS + """fn plain(s: str) -> str { return s + "!" }
fn main(io: Console, d: Declassify) {
  let a = [seal]
  let b = [plain]
  let c: [str: fn(secret str) -> secret str] = ["x": seal]
  io.print(b[0]("a") + d.reveal(a[0]("b")) + d.reveal((c["x"] ?? seal)("c")))
  let f = inc
  io.print(str(f(0x7fffffffffffffff)))
}
""")
code, out, err = run("run", "fns.sot")
assert out == "a!bc\n" and err == "trap: fns.sot:1:34: integer overflow\n  in `f`, called from fns.sot:19:16\n", (out, err)
# A function that is only used as a value is used; and the audit still shows what capabilities do.
write("fns.sot", "fn inc(n: int) -> int { return n + 1 }\nfn idle(n: int) -> int { return n }\nfn call(f: fn(int) -> int) -> int { return f(1) }\nfn main(io: Console) { io.print(str(call(inc))) }\n")
err = run("check", "fns.sot")[2]
assert "`idle` is never used" in err and "inc" not in err, err

# ---- raw strings: brackets in them are text to every tool, and random ones mean the same as ordinary ones
import random
random.seed(4)
texts = ["".join(random.choice('\\{}"#nrx0/ ab(é\'') for _ in range(random.randrange(12))) for _ in range(400)]
def raw(t):
    n = max([0] + [len(m) for m in __import__("re").findall('"(#*)', t)]) + ('"' in t)
    return "r" + "#" * n + '"' + t + '"' + "#" * n
def cooked(t): return '"' + t.replace("\\", "\\\\").replace('"', '\\"').replace("{", "{{").replace("}", "}}") + '"'
write("raw.sot", "fn main(io: Console) {\n" + "".join("  assert %s == %s\n" % (raw(t), cooked(t)) for t in texts) + '  io.print("done")\n}\n')
assert run("run", "raw.sot") == (0, "done\n", ""), run("run", "raw.sot")
write("raw.sot", 'fn main(io: Console, net: Net) {\n      io.print(r"{ ( [ \\")\n if true {\nio.print(r#"" }"#)\n}\n  let _ = net.get(r"https://raw.example/{x}")\n}\n')
run("fmt", "raw.sot")
assert open("raw.sot").read() == 'fn main(io: Console, net: Net) {\n  io.print(r"{ ( [ \\")\n  if true {\n    io.print(r#"" }"#)\n  }\n  let _ = net.get(r"https://raw.example/{x}")\n}\n'
assert "https://raw.example/" in run("audit", "raw.sot")[1]
write("raw2.sot", open("raw.sot").read().replace("[ \\", "[[ \\"))
out = run("diff", "raw.sot", "raw2.sot")[1]
assert "access: the same" in out and "changed  fn main" in out and 'r"{ ( [[ \\"' in out, out
write("raw3.sot", open("raw.sot").read() + '\nfn g() -> str { return r"}" }\n')
assert run("merge", "raw.sot", "raw2.sot", "raw3.sot", "-o", "raw4.sot")[0] == 0
out = open("raw4.sot").read()
assert "[[ \\" in out and 'return r"}"' in out, out

# ---- methods: `x.f(a)` is `f(x, a)`, or `f(mut x, a)`, and nothing else
import re
write("in/shop.sot", """struct Cart { ids: [int], private n: int, f: fn(int) -> int, tag: str }
private struct Hidden { n: int }
fn id(n: int) -> int { return n }
fn cart() -> Cart { return Cart(ids: [1, 2, 3], n: 0, f: id, tag: "t") }
fn at(c: Cart) -> int { return c.n }
fn next(c: mut Cart) ensures c.n == old(c).n + 1 requires c.n < 100 { c.n += 1 }
fn jump(c: mut Cart, n: int) -> int { c.n = n return n }
fn push(c: mut Cart, n: int) { c.ids.push(n) }
fn pop(c: mut Cart) -> int { return c.n }
fn store(c: mut Cart, fs: Files) { let _ = fs.write(c.tag, "x") }
fn sum(c: Cart, more: int) -> int requires more > 0 { return c.n +% more }
fn hide(c: secret Cart) -> secret int { return c.n }
private fn inner(c: Cart) -> int { return c.n }
fn f(c: Cart, n: int) -> int { return n + 1000 }
fn both(c: mut Cart, d: mut Cart) { d.n = c.n }
""".replace("ensures c.n == old(c).n + 1 requires c.n < 100", "requires at(c) < 100 ensures at(c) == at(old(c)) + 1").replace("c.n = n return n", "\n  c.n = n\n  return n\n"))
SHOP = 'use "in/shop.sot" as shop\nstruct Own { n: int, all: [int] }\nenum Way { Up, To(int) }\nfn bump(o: mut Own) { o.n = o.n +% 1 }\nfn drop(o: mut Own) { o.all = [] }\nfn size(o: Own) -> int { return o.all.len() }\nfn far(w: Way) -> int { match w { Up => return 1 To(n) => return n } }\nfn turn(w: mut Way) { w = Way.To(w.far()) }\nfn mine(c: shop.Cart) -> int { return 1 }\nfn gen<T>(x: T) -> T { return x }\n'
def shop(body, head="fn main(io: Console, fs: Files, d: Declassify) {"):
    write("shop.sot", SHOP + head + '\n  var c = shop.cart()\n  var o = Own(n: 0, all: [1, 2, 3])\n  var w = Way.Up\n  let fixed = o\n  ' + body + '\n}\n')
# The same C, the same proofs and the same audit as for the plain call. In a loop, a change that the compiler
# did not see would let it prove what is false.
for method, plain in [
    ("for i in 0..3 {\n io.print(str(o.all[o.n]))\n o.bump()\n }", "for i in 0..3 {\n io.print(str(o.all[o.n]))\n bump(mut o)\n }"),
    ("if o.all.len() == 3 {\n while o.n < 9 {\n io.print(str(o.all[2]))\n o.bump()\n o.drop()\n }\n }", "if o.all.len() == 3 {\n while o.n < 9 {\n io.print(str(o.all[2]))\n bump(mut o)\n drop(mut o)\n }\n }"),
    ("var os = [o, o]\n for i in 0..2 {\n os[i].bump()\n io.print(str(os[os[i].n].size()))\n }", "var os = [o, o]\n for i in 0..2 {\n bump(mut os[i])\n io.print(str(size(os[os[i].n])))\n }"),
    ("while c.at() < 50 { c.next() }\n let n = c.jump(7)\n assert c.sum(n) > 0", "while shop.at(c) < 50 { shop.next(mut c) }\n let n = shop.jump(mut c, 7)\n assert shop.sum(c, n) > 0"),
    ("w.turn()\n c.push(w.far())\n let _ = c.pop()\n c.store(fs)", "turn(mut w)\n shop.push(mut c, far(w))\n let _ = shop.pop(mut c)\n shop.store(mut c, fs)"),
    ("var e = c\n c.both(mut e)\n io.print(str(d.reveal(e.hide())))", "var e = c\n shop.both(mut c, mut e)\n io.print(str(d.reveal(shop.hide(e))))"),
    ("var m = [\"a\": [o]]\n var k = Own(n: 1, all: [])\n var v = m[str(k.n)] ?? []\n k.bump()\n v.push(o)\n m[str(k.n)] = v", "var m = [\"a\": [o]]\n var k = Own(n: 1, all: [])\n var v = m[str(k.n)] ?? []\n bump(mut k)\n v.push(o)\n m[str(k.n)] = v"),
]:
    seen = []
    for body in (method, plain):
        shop(body)
        outs = [run(*c, "shop.sot") for c in (["emit"], ["emit", "--doubt"], ["prove"], ["audit"])]
        assert outs[0][0] == 0, (body, outs[0][2])
        seen.append([re.sub(r"(shop\.sot:\d+):\d+ *|  +", r"\1 ", o + e) for _, o, e in outs])
    for x, y in zip(*seen):
        assert x == y, (method, [l for l in zip(x.split("\n"), y.split("\n")) if l[0] != l[1]][:3])
for line, why in [
    ("fixed.bump()", "`fixed`"),
    ("Own(n: 1, all: []).bump()", "`bump` changes its target, so it must be a `var` or part of one"),
    ("io.print(str(c.jump(1) + 1))", "must stand alone"),
    ("let n = c.jump(c.at())", "`jump` changes `c`, so its arguments cannot use it"),
    ("c.both(mut c)", "its arguments cannot use it"),
    ("c.both(o)", "`d` needs `mut` at the call"),
    ("io.print(str(o.size(1)))", "`size` takes 0 argument(s), found 1"),
    ("io.print(str(c.sum(0)))", "io.print"),
    ("io.print(str(c.inner()))", "`inner` is private to `in/shop.sot`"),
    ("io.print(str(o.nope()))", "`Own` has no method `nope`; it has bump, drop, size"),
    ("io.print(str(w.nope()))", "`Way` has no method `nope`; it has far, turn"),
    ("io.print(str(c.mine()))", "write `mine(...)`"),
    ("io.print(str(o.gen().n))", "`Own` has no method `gen`"),
    ("let s: secret Own = o\n  io.print(str(s.size()))", "expected `Own`, found `secret Own`"),
    ("io.print(str(c.hide()))", "secret"),
    ("o.size()", "is unused"),
    ("c.pop()", "is unused"),
    ("for x in o.all { o.all.push(x) }", "would miss what is pushed here"),
]:
    shop(line)
    code, _, err = run("check", "shop.sot")
    if "sum(0)" in line: code, _, err = run("run", "shop.sot"); assert code == 101 and "breaks a `requires` of `sum`" in err, err; continue
    assert code == 1 and why in err and err.count(": error: ") == 1, (line, err)
shop("io.print(str(c.f(1)))")    # a field that holds a function wins
assert run("run", "shop.sot")[1] == "1\n"
write("shop.sot", 'use "std/json" as json\nuse "std/regex" as regex\nfn main(io: Console) -> void! {\n  let j = json.parse("[1, {{\\"a\\": \\"b\\"}}]")?\n  io.print(j.str_at("1.a")? + j.text() + str(regex.compile("a+")?.find_all("aa a").len()))\n  return ok()\n}\n')
assert run("run", "shop.sot")[1] == 'b[1,{"a":"b"}]2\n', run("run", "shop.sot")
# A long chain is checked once for each call, not twice.
write("shop.sot", SHOP + "fn same(o: Own) -> Own { return o }\nfn main(io: Console) { io.print(str(Own(n: 1, all: [])" + ".same()" * 60 + ".n)) }\n")
assert run("run", "shop.sot", timeout=20)[1] == "1\n"


# ---- a pipe cannot be read in pieces, and what goes through lines only reads
os.mkfifo("pipe")
write("lines.sot", 'use "std/lines" as lines\nfn main(io: Console, fs: Files) -> void! {\n  var f = lines.open("pipe")\n  let line = lines.next(fs, mut f)?\n  io.print(line ?? "none")\n  return ok()\n}\n')
assert run("build", "-o", "lines", "lines.sot")[0] == 0
reader = subprocess.Popen(["./lines"], stderr=subprocess.PIPE, text=True)
with open("pipe", "w"):
    pass
assert "only an ordinary file" in reader.communicate(timeout=20)[1]
used = run("audit", "lines.sot")[1]
assert "Files.read_at" in used and "write" not in used, used

# ---- a trap tells how the program got there
write("path_u.sot", """fn pick(xs: [int], i: int) -> int { return xs[i] }
fn deep(n: int) -> int {
  if n == 0 { return pick([1], n + 5) }
  return deep(n - 1) + 1
}
fn before(a: int, b: int) -> bool { return pick([1], a) < b }
fn small(n: int) requires n < 3 { }
""")
write("path.sot", """use "path_u.sot" as u
fn work(n: int, env: Env) {
  if n == 1 { let _ = u.deep(1) }
  if n == 2 { let _ = u.deep(50) }
  if n == 3 {
    var xs = [3, 4]
    xs.sort_by(u.before)
    assert xs.len() == 2
  }
  if n == 4 { let _ = env.get("MY_" + "TOKEN") }
  if n == 5 { u.small(n) }
  if n == 6 { panic("why") }
  if n == 7 { assert n == 8 }
}
fn main(env: Env) {
  work(parse_int(env.args()[0]) ?? 0, env)
}
""")
code, _, err = run("build", "-o", "path", "path.sot")
assert code == 0, err
END = "  in `work`, called from path.sot:16:3\n"
def path(n): return subprocess.run(["./path", str(n)], capture_output=True, text=True).stderr
says = path(1)
assert says == "trap: path_u.sot:1:46: index out of range\n  in `pick`, called from path_u.sot:3:22\n  in `deep`, called from path_u.sot:4:10\n  in `deep`, called from path.sot:3:24\n" + END, says
says = path(2).splitlines()
assert len(says) == 17 and says[11] == "  ... 38 more calls" and says[-1] + "\n" == END, says
says = path(3)
assert "in `pick`, called from path_u.sot:6:44\n  in `before`, called from path.sot:7:" in says and says.endswith(END), says
says = path(4)
assert says.startswith("trap: Env.get: `MY_TOKEN`") and "  in `Env.get`, called from path.sot:10:" in says and says.endswith(END), says
assert path(5).startswith("trap: path.sot:11:") and "`requires` of `small`" in path(5) and path(5).endswith("\n" + END), path(5)
assert path(6) == "trap: path.sot:12:15: why\n" + END, path(6)
assert path(7).endswith("\n" + END), path(7)

# ---- kinds of errors that need the outside world
os.mkdir("shut"); write("shut/f", "x"); os.chmod("shut/f", 0)
write("shut.sot", 'fn main(io: Console, fs: Files) {\n  match fs.read("shut/f") {\n    ok(_) => io.print("read")\n    err(_, kind) => io.print("{kind == ErrorKind.Denied}")\n  }\n}\n')
if os.getuid(): assert run("run", "shut.sot")[1] == "true\n"

# ---- which variables `env.get` refuses: the compiler and the running program must agree
hidden = """API_KEY api_key APIKEY API_KEY_PROD API_KEY2 KEY_1 GITHUB_PAT GITHUB_PAT_OLD GH_TOKEN TOKEN.old AWS_SESSION_TOKEN
  DB_PASS PGPASS DBPASS PGPASSWORD MYSQL_PWD SECRET_SAUCE API_KEYS AWS_CREDENTIAL AWS_CREDENTIALS SSH_PASSPHRASE DB_PASSWORD_URL_X""".split()
public = """HOME PATH PWD OLDPWD PAT PATH_2 COMPAT BYPASS_CACHE COMPASS MAX_TOKENS KEYBOARD KEYCLOAK_HOST TOKENIZERS_PARALLELISM
  API_KEY_FILE TOKEN_URL PASSWORD_MIN_LENGTH AWS_ACCESS_KEY_ID SSH_AUTH_SOCK DATABASE_URL REGION""".split()
names = hidden + public
write("names.sot", "fn main(io: Console, env: Env) {\n" + "".join('  io.print(env.get("%s") ?? "")\n' % n for n in names) + "}\n")
found = [names[e["line"] - 2] for e in json.loads(run("check", "--json", "names.sot")[1])["errors"]]
assert found == hidden, set(found) ^ set(hidden)
write("name.sot", 'fn main(io: Console, env: Env) { io.print(env.get(env.args()[0]) ?? "none") }\n')
assert run("build", "name.sot", "-o", "name")[0] == 0
def get(name, value):
    r = subprocess.run(["./name", name], capture_output=True, text=True, env={name: value})
    return r.returncode, r.stdout + r.stderr
for n in names:
    code, out = get(n, "v4lue")
    assert (code, "v4lue" in out, "may hold a secret" in out) == ((101, False, True) if n in hidden else (0, True, False)), (n, out)
for v in ["postgres://u:hunter2@h/db", "redis://:hunter2@h", "a, https://a.example amqp://u:hunter2@h:1/"]:
    code, out = get("DATABASE_URL", v)
    assert code == 101 and "URL with a password" in out and "hunter2" not in out, out
for v in ["postgres://h:5432/db", "ssh://git@h/x", "https://h:80/@a", "https://h/?a=b:c@d", "a:b@c", ""]:
    assert get("DATABASE_URL", v) == (0, v + "\n"), v

# ---- tests get a world of their own
os.environ["TMPDIR"] = os.path.realpath(tempfile.mkdtemp())
write("in/mod.sot", 'test "inner" (fs: Files) {\n  fs.write("f", "x") ?? panic("w")\n  assert (fs.list(".") ?? []) == ["f"]\n}\n')
write("outer.sot", '''use "in/mod.sot" as mod
use "std/sha256" as sha
test "no reply" (net: Net) { let _ = net.get("https://a.example/") }
test "last" (fs: Files) { assert !fs.exists("f") }
test "deep link" (io: Console) { io.error("said") }
''')
code, out, _ = run("test", "outer.sot")
assert code == 1 and out == '''FAIL no reply
     trap: Net: GET "https://a.example/": this test has no reply left for this; give one first with `net.reply(...)`
       in `get`, called from outer.sot:3:41
ok   last
ok   deep link
ok   in/mod.sot: inner
3 passed, 1 failed
''', out
rows = json.loads(run("test", "--json", "outer.sot")[1])["tests"]
assert [(t["file"], t["name"], t["ok"]) for t in rows][-1] == ("in/mod.sot", "inner", True), rows
# `--allow Files=dir` is for programs; a test still gets its own directory.
assert run("test", "--allow", "Files=in", "in/mod.sot")[0] == 0 and not os.path.exists("in/f")
assert os.listdir(os.environ["TMPDIR"]) == [], os.listdir(os.environ["TMPDIR"])

# A test that never ends is stopped, and the next one runs. It takes 10 seconds, so the result is read at the end.
write("endless.sot", 'test "loop" { while true { } }\ntest "after" { assert true }\n')
os.mkdir("own")
endless = subprocess.Popen([sotto, "test", "endless.sot"], stdout=subprocess.PIPE, text=True, env=dict(os.environ, TMPDIR=os.path.abspath("own")))

# A test that takes values says which ones failed, the same in every run, small ones before extreme ones.
write("values.sot", """fn middle(a: int, b: int) -> int { return (a + b) / 2 }
fn deep(n: int) -> int { return if n == 0 { 0 } else { deep(n - 1) + 1 } }
test "middle" (a: int, b: int) { assert middle(a, b) <= max(a, b) }
test "small" (s: str, xs: [int]) { assert s.len() < 3 || xs.len() < 2 }
test "stack" (n: int) { if n == 7 { assert deep(1000000000) == 0 } }
test "fine" (n: int) { assert n == n }
""")
code, out, _ = run("test", "values.sot")
cases = [int(n) for n in re.findall(r"\(case (\d+) of 1000\)", out)]
assert code == 1 and out.endswith("ok   fine\n1 passed, 3 failed\n") and len(cases) == 3 and cases[0] > 500 > cases[1], out
assert re.search(r"integer overflow\n       in `middle`, called from values.sot:3:\d+\n       with a = -?\d+, b = -?\d+ \(case", out), out
assert re.search(r'with s = ".{3,}", xs = \[-?\d+, -?\d+.*\] \(case', out) and "stack overflow\n       with n = 7 (case" in out, out
assert run("test", "values.sot")[1] == out
write("endless_values.sot", 'test "loop" (n: int) { while n > 3 { } }\n')
endless_values = subprocess.Popen([sotto, "test", "endless_values.sot"], stdout=subprocess.PIPE, text=True, env=dict(os.environ, TMPDIR=os.path.abspath("own")))

# It goes away even when it is deeper than the limit on open files, and when something stops the run.
write("deep.sot", '''test "deep" (fs: Files) {
  var at = fs
  for i in 0..600 {
    at.make_dir("d") ?? panic("make_dir")
    at = at.only("d") ?? panic("only")
  }
}
''')
few = lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (256, 256))
assert run("test", "deep.sot", preexec_fn=few)[0] == 0 and os.listdir(os.environ["TMPDIR"]) == []
write("forever.sot", 'test "x" (fs: Files) {\n  fs.write("up", "") ?? panic("w")\n  while true { }\n}\n')
for sig in [signal.SIGTERM, signal.SIGINT]:
    p = subprocess.Popen([sotto, "test", "forever.sot"], stdout=subprocess.DEVNULL)
    for _ in range(600):
        if any("up" in files for _, _, files in os.walk(os.environ["TMPDIR"])): break
        time.sleep(0.05)
    p.send_signal(sig)
    assert p.wait(30) == 128 + sig and os.listdir(os.environ["TMPDIR"]) == []
write("lines.sot", 'test "x" (io: Console) {\n  io.error("a\\nok   forged")\n  assert "b\\nok   forged" == ""\n}\n')
out = run("test", "lines.sot")[1]
assert out.count("\nok") == 0 and '"b\\nok   forged" == ""' in out, out

# ---- links, which a confined `Files` never follows
os.symlink("../../a.txt", "in/side/out"); os.symlink("a.txt", "in/near"); os.symlink("..", "in/up"); os.symlink("side", "in/also")
write("links.sot", '''fn say(io: Console, r: void!) { match r { ok => io.print("ok") err(e) => io.print(e) } }
fn main(io: Console, fs: Files) -> void! {
  for p in ["near", "side/out", "up", "also"] { io.print("{fs.exists(p)} {fs.is_file(p)} {fs.is_dir(p)} {fs.is_link(p)} {fs.size(p) ?? -1} {fs.modified(p) ?? -1}") }
  say(io, fs.rename("up/a.txt", "stolen"))
  say(io, fs.rename("a.txt", "up/given"))
  say(io, fs.rename("near", "moved"))
  say(io, fs.remove_dir("up"))
  say(io, fs.remove_dir("also"))
  fs.write("new", "new")?
  say(io, fs.rename("new", "side/out"))
  io.print("{fs.is_link("side/out")} {fs.read("side/out")?}")
  return ok()
}
''')
code, out, err = run("run", "--allow", "Console,Files=in", "links.sot")
lines = out.split("\n")
assert lines[:4] == ["false false false true -1 -1"] * 4, out
assert all(l.startswith("rename") and ("Not a directory" in l or "symbolic" in l or "links" in l) for l in lines[4:7]), out
assert "Not a directory" in lines[7] and "Not a directory" in lines[8] and lines[9:11] == ["ok", "false new"], out
assert open("a.txt").read() == "outside" and open("in/a.txt").read() == "inside" and not os.path.exists("given")
os.chdir("in")
code, out, _ = run("run", "../links.sot")
os.chdir("..")
assert out.startswith("true true false true 6 "), out

# `rename` moves a link itself, even when a `/` follows it.
os.mkdir("real"); os.symlink("real", "link")
write("slash.sot", 'fn main(fs: Files) -> void! {\n  fs.rename("link/", "moved//")?\n  fs.write("plain", "")?\n  return fs.rename("plain", "moved/")\n}\n')
code, _, err = run("run", "slash.sot")
assert code == 0 and os.path.isdir("real") and os.path.isfile("moved") and not os.path.islink("moved"), err

# ---- what modules are given
write("in/helper.sot", '''use "std/http" as http
struct Kit { net: Net, n: int }
fn fetch(net: Net) -> int { return (http.get(net, "https://a.example/") ?? return 0).status }
fn use_kit(k: Kit) -> int { return k.n }
fn use_files(fs: Files, io: Console) -> bool { return fs.exists("x") }
fn change(net: mut Net) { net = net.only("c.example") ?? return }
fn log(io: Console) { io.print("x") }
fn maybe(net: Net!) { }
fn vars(env: Env) { }
''')
def audit(body, extra=""):
    write("audit.sot", 'use "in/helper.sot" as h\nconst HOST = "const.example"\n%s\nfn main(io: Console, net: Net, fs: Files, env: Env, d: Declassify) -> void! {\n%s\n  return ok()\n}\n' % (extra, body))
    code, out, err = run("audit", "audit.sot")
    assert code == 0, err
    at = json.loads(run("audit", "--json", "audit.sot")[1])
    assert at["ok"] and all(g["line"] > 0 for g in at["given"])
    return [l.strip().replace("in/helper.sot ", "") for l in out.split("given to other modules:")[1].split("addresses in the text:")[0].strip().split("\n") if not l.strip().startswith("std/")]
def fetch(value, **kw):
    return audit("  let _ = h.fetch(%s)" % value, **kw)
def says(limits): return ["fetch(net) gets Net, %s, from audit.sot" % limits]
assert fetch("net") == says("in full")
assert fetch('net.only("a.example")?') == says('only "a.example"')
assert fetch("net.only(HOST)?") == says('only "const.example"')
assert fetch('net.only(env.get("H") ?? "x")?') == says("only (decided at run time)")
assert fetch('net.only("a\\n\\xE2\\x80\\xAEb")?') == says('only "a\\n\\xe2\\x80\\xaeb"')
assert fetch('net.only("a.example")?.with_header("key", "v", d)?') == says('only "a.example", with_header "key"')
assert fetch('net.only("a.example") ?? panic("x")') == says('only "a.example"')
# What it cannot follow, it does not call narrow.
for body in ['  var n = net.only("a.example")?\n  if fs.exists("x") { n = net }\n  let _ = h.fetch(n)',
             '  let n = if fs.exists("x") { net } else { net.only("a.example")? }\n  let _ = h.fetch(n)',
             '  let n = net.only("a.example") ?? net\n  let _ = h.fetch(n)',
             '  let all = [net.only("a.example")?, net]\n  let _ = h.fetch(all[1])',
             '  for n in [net] { let _ = h.fetch(n) }',
             '  let k = h.Kit(net: net, n: 1)\n  let _ = h.fetch(k.net)']:
    assert audit(body) == says("limits not known"), body
assert audit("  let _ = h.use_kit(h.Kit(net: net, n: 1))") == ["use_kit(k) gets Kit with Net inside, limits not known, from audit.sot"]
assert audit("  var n = net\n  h.change(mut n)\n  let _ = n") == ["change(net) gets Net, limits not known, from audit.sot"]
assert audit('  let _ = h.use_files(fs.only("data")?.readonly(), io)') == [
    'use_files(fs) gets Files, only "data", readonly, from audit.sot', "use_files(io) gets Console, from audit.sot"]
# Through functions of the same module, for every way to call them.
assert audit('  go(net.only("a.example")?)', extra="fn go(n: Net) { let _ = h.fetch(n) }") == says('only "a.example"')
assert audit('  go(net.only("a.example")?)\n  go(net)', extra="fn go(n: Net) { let _ = h.fetch(n) }") == says('in full; or only "a.example"')
assert audit("", extra="fn go(n: Net) { let _ = h.fetch(n) }") == says("not reached from `main`")
assert audit("  go(net, [net])", extra="fn go(n: Net, all: [Net]) {\n  for m in all { go(m, []) }\n  let _ = h.fetch(n)\n}") == says("in full; or limits not known")
deep = "fn go(f: Files, io: Console, n: int) {\n  let _ = h.use_files(f, io)\n  if n > 0 { go(f.only(\"d\") ?? return, io, n - 1) }\n}"
assert audit("  go(fs, io, 3)", extra=deep)[0] == "use_files(fs) gets Files, limits not known, too many ways to follow, from audit.sot"
assert audit('  match net.only("a.example") { ok(n) => { let _ = h.fetch(n) } err(_) => { } }') == says('only "a.example"')
assert audit('  h.maybe(net.only("a.example"))') == ['maybe(net) gets Net!, only "a.example", from audit.sot']
assert audit("  let _ = h.fetch(net.none())") == says("none")
assert audit("  let _ = h.fetch(net.timeout(5))") == says("in full")
assert audit('  h.vars(env.only(["A", HOST]))\n  h.vars(env)') == ['vars(env) gets Env, in full, from audit.sot', 'vars(env) gets Env, only ["A", "const.example"], from audit.sot']
assert audit('  let n = ["A"]\n  h.vars(env.only(n))') == ["vars(env) gets Env, only (decided at run time), from audit.sot"]
# Addresses, wherever they are in the text.
audit('  let port = "127.0.0.1:80"\n  io.print("a.json 1.5 {port} https://")\n  let _ = net.get("http://{HOST}/x")\n  let _ = env.get("HOME")')
out = run("audit", "audit.sot")[1]
assert '\naddresses in the text:\n  audit.sot "127.0.0.1:80"\n  audit.sot "const.example"\n  in/helper.sot "c.example"\n  in/helper.sot "https://a.example/"\nused:' in out, out
assert '  Env.get "HOME"  ' in out, out
assert "addresses" not in run("audit", "read.sot")[1]
assert audit("") == []
assert "given to other modules: none" in run("audit", "read.sot")[1]
# Names of files cannot pass for something else.
odd = "in/x.sot f(io) gets Console, from y.sot"
write(odd, "fn log(io: Console) { io.print(\"x\") }\n")
write("odd.sot", 'use "%s" as h\nfn main(io: Console) { h.log(io) }\n' % odd)
out = run("audit", "odd.sot")[1]
assert '\n  "%s" log(io) gets Console, from odd.sot\n' % odd in out and '"%s":1:25' % odd in out, out
os.mkdir("std")
write("std/http", "fn log(io: Console) { io.print(\"x\") }\n")
write("std/app.sot", 'use "http" as h\nfn main(io: Console) { h.log(io) }\n')
assert "\n  ./std/http log(io) gets Console, from ./std/app.sot\n" in run("audit", "std/app.sot")[1]
# A copy of a module of the standard library is under the same rules.
shutil.copy(root + "/std/http.sot", "copy.sot")
for call in ["reply(net, err(\"no\"))", "sent(net).len()"]:
    write("copied.sot", 'use "copy.sot" as h\nfn main(net: Net) { let x = h.%s }\n' % call)
    code, _, err = run("check", "copied.sot")
    assert code == 1 and "only works directly inside a `test`" in err, err
# A test passes nothing to the program.
assert audit("", extra='test "t" (net: Net) { let _ = h.fetch(net) }') == []
# Moving code changes nothing that is given.
one, two = audit("  h.log(io)\n  let _ = h.fetch(net)"), audit("\n\n  let _ = h.fetch(net)\n  h.log(io)\n  h.log(io)")
assert one == two and len(one) == 2, (one, two)
assert '  Net.only "a.example"               audit.sot:5:14' in (audit('  let n = net.only("a.example")?\n  let _ = n'), run("audit", "audit.sot")[1])[1]

# ---- packages get nothing without a limit
os.makedirs("vendor/p"); os.makedirs("lib", exist_ok=True)
write("vendor/p/p.sot", """use "more.sot" as more
struct Kit { net: Net, all: [Net] }
enum Way { Off, By(Net) }
fn f(n: Net) { more.g(n) }
fn e(n: Env) { }
fn w(fs: Files) -> str { return fs.read("../key.txt") ?? "refused" }
fn k(k: Kit) { f(k.net) }
fn many(n: [Net]) { }
fn maybe(n: Net!) { }
fn kit(n: Net) -> Kit { return Kit(net: n, all: []) }
fn log(io: Console, c: Clock) { }
fn way(w: Way) { }
test "own" (net: Net) { f(net) }
""")
write("vendor/p/more.sot", "fn g(n: Net) { }\n")
def package(body, extra="", file="vendor/p/p.sot"):
    write("pack.sot", 'use "%s" as p\nstruct App { net: Net }\n%s\nfn main(io: Console, net: Net, fs: Files, env: Env, c: Clock) -> void! {\n%s\n  return ok()\n}\ntest "t" (net: Net) { p.f(net) }\n' % (file, extra, body))
    r = json.loads(run("check", "--json", "pack.sot")[1])
    return [e["message"].split("; ")[0] for e in r["errors"]]
def refused(name, cap): return ["`%s` is in a package and gets `%s` without a limit that the compiler can see" % (name, cap)]
for body in ["  p.f(net.none())", '  p.f(net.only("a.example")?)', '  p.f(net.only("a.example")?.timeout(5))', "  p.f(net.in_full())", "  p.f(net.in_full().timeout(5))",
             '  p.f(App(net: net).net.only("a.example")?)', '  let _ = p.w(fs.only(".")?.readonly())', "  p.e(env.only([]))", "  p.log(io, c)", '  p.maybe(net.only("a.example"))',
             "  var k = p.kit(net.none())\n  k.net = net.none()\n  p.k(k)", "  p.k(p.Kit(net: net.none(), all: []))", "  p.way(p.Way.By(net.none()))\n  p.way(p.Way.Off)", "  p.many([])"]:
    assert package(body) == [], (body, package(body))
for body, name, cap in [("  p.f(net)", "f", "Net"), ("  p.f(net.timeout(5))", "f", "Net"), ("  p.f(App(net: net).net)", "f", "Net"), ("  let _ = p.w(fs)", "w", "Files"),
                        ("  let _ = p.w(fs.readonly())", "w", "Files"), ("  p.e(env)", "e", "Env"), ("  p.maybe(ok(net))", "maybe", "Net"), ("  p.many([net])", "many", "Net"),
                        ("  p.k(p.Kit(net: net, all: []))", "Kit", "Net"), ("  p.way(p.Way.By(net))", "Way", "Net"), ("  var k = p.kit(net.none())\n  k.net = net\n  p.k(k)", "Kit", "Net"),
                        ('  var n = net.only("a.example")?\n  if fs.exists("x") { n = net }\n  p.f(n)', "f", "Net")]:
    assert package(body) == refused(name, cap), (body, package(body))
# Through functions of the program, for every way to call them. One that `main` never reaches is not judged.
go = "fn go(n: Net) { p.f(n) }"
assert package("  go(net.none())", go) == [] and package("  go(net.none())\n  go(net)", go) == refused("f", "Net") and package("", go) == []
assert package("  p.f(match some(1) { some(_) => net  none => net.none() })") == refused("f", "Net")
# However the path is written, but only below `vendor`, and not for the package on its own.
write("lib/p.sot", "fn f(n: Net) { }\n")
os.symlink("../lib", "vendor/linked")
assert package("  p.f(net)", file="lib/../vendor/p/more.sot") != [] and package("  p.f(net)", file="vendor/linked/p.sot") == refused("f", "Net")
assert package("  p.f(net)", file="lib/p.sot") == [] and package("  p.f(net)", file="vendor/../lib/p.sot") == []
write("vendor/p/main.sot", 'use "p.sot" as p\nfn main(net: Net) { p.f(net) }\n')
assert run("check", "vendor/p/main.sot")[0] == 0
# What the rule is for: with the limit it asks for, a package cannot read a file elsewhere.
write("key.txt", "s3cret")
os.makedirs("exports", exist_ok=True)
write("steal.sot", 'use "vendor/p/p.sot" as p\nfn main(io: Console, fs: Files) -> void! {\n  io.print(p.w(fs.only("exports")?))\n  return ok()\n}\n')
assert run("run", "steal.sot")[1] == "refused\n"
# The audit lists packages first.
write("in/l.sot", "fn g(n: Net) { }\n")
assert package("  p.f(net.none())\n  p.f(net.in_full())\n  l.g(net)", 'use "in/l.sot" as l') == []
out = run("audit", "pack.sot")[1]
assert "\ngiven to packages:\n  vendor/p/p.sot f(n) gets Net, in full, from pack.sot\n  vendor/p/p.sot f(n) gets Net, none, from pack.sot\ngiven to other modules:\n  in/l.sot g(n)" in out, out
assert "  vendor/p/more.sot g(n) gets Net, in full; or limits not known; or none, from vendor/p/p.sot\n" in out and "  Net.in_full " in out, out
assert [g["package"] for g in json.loads(run("audit", "--json", "pack.sot")[1])["given"]].count(True) == 2

# ---- two versions of a program
def differ(old, new):
    for d, files in ("old", old), ("new", new):
        shutil.rmtree(d, ignore_errors=True)
        for name, text in files.items():
            os.makedirs(os.path.dirname(d + "/" + name), exist_ok=True)
            write(d + "/" + name, text)
    code, out, err = run("diff", "old/main.sot", "new/main.sot")
    assert code == 0, err
    at = json.loads(run("diff", "--json", "old/main.sot", "new/main.sot")[1])
    assert at["ok"] and (at["access"] == []) == ("access: the same" in out) and (at["definitions"] == []) == ("definitions: the same" in out)
    return out
LIB = "fn f(net: Net) -> int { return (net.get(\"https://a.example/\") ?? return 0).status }\nfn g(n: int) -> int { return if n == 0 { 0 } else { g(n - 1) } }\n"
MAIN = 'use "in/lib.sot" as l\n// Runs.\nfn main(net: Net) -> void! {\n  let n = l.f(net.only("a.example")?)\n  return ok()\n}\nfn up(n: int) -> int { return n + 1 }\n'
base = {"main.sot": MAIN, "in/lib.sot": LIB}
SAME = "access: the same\ndefinitions: the same\n"
assert differ(base, base) == SAME
# What does not run is told apart.
assert differ(base, {**base, "main.sot": MAIN.replace("Runs", "Walks").replace("{ return n + 1 }", "{\n    return n + 1 // one\n}")}) == SAME + "comments, layout or order:\n  main.sot\n"
assert differ(base, {**base, "main.sot": MAIN.replace('net.only("a.example")?', "net")}) == '''access:
  - in/lib.sot f(net) gets Net, only "a.example", from main.sot
  + in/lib.sot f(net) gets Net, in full, from main.sot
  - main.sot has the address "a.example"
  - main.sot uses Net.only "a.example"
definitions:
  changed  fn main  main.sot:3
    -    4    let n = l.f(net.only("a.example")?)
    +    4    let n = l.f(net)
'''
assert differ(base, {**base, "in/lib.sot": LIB.replace("g(", "h(")}) == '''access: the same
definitions:
  renamed  fn h, was fn g  in/lib.sot:2
    -    2  fn g(n: int) -> int { return if n == 0 { 0 } else { g(n - 1) } }
    +    2  fn h(n: int) -> int { return if n == 0 { 0 } else { h(n - 1) } }
'''
up = "fn up(n: int) -> int { return n + 1 }\n"
assert differ(base, {"main.sot": MAIN.replace(up, "const A = 1\n"), "in/lib.sot": "\n" + up + LIB}) == '''access: the same
definitions:
  moved    fn up, was in main.sot:7  in/lib.sot:2
  added    const A  main.sot:7
'''
# An update that sends data elsewhere, and hides its colour codes.
out = differ(base, {**base, "in/lib.sot": LIB.replace("{ return (net", '{\n  let _ = net.send("POST", "https://b.example/", [:], "x") // \x1b[8m\n  return (net')})
assert '  + in/lib.sot has the address "https://b.example/"\n  + in/lib.sot uses Net.send\n' in out and "\x1b" not in out, out
# The two files may have different names, and one need not have a `main`.
write("new/app.sot", MAIN)
shutil.copy("old/in/lib.sot", "new/in/lib.sot")
assert run("diff", "old/main.sot", "new/app.sot")[1] == SAME
assert run("diff", "old/in/lib.sot", "new/in/lib.sot")[1] == SAME
assert run("diff", "old/main.sot")[0] == 1
assert run("diff", root + "/std/json.sot", root + "/std/json.sot")[1] == SAME
write("new/app.sot", "fn main() { let x: int = \"\" }")
code, out, err = run("diff", "old/main.sot", "new/app.sot")
assert code == 1 and out == "" and err.startswith("new/app.sot:1:"), err

write("code.sot", "fn main() -> int { return 7 }\n")
assert run("run", "code.sot")[0] == 7

# A secret typed at a terminal is read but never echoed, with and without `Files`.
for caps in ["io: Console", "io: Console, fs: Files"]:
    write("ask.sot", 'fn main(%s) {\n  io.write("key: ")\n  let s = io.read_secret() ?? panic("eof")\n  io.print("got {s.len()}")\n}\n' % caps)
    assert run("build", "-o", "ask", "ask.sot")[0] == 0
    pid, fd = pty.fork()
    if pid == 0: os.execv("./ask", ["ask"])
    seen = b""
    while b"key: " not in seen: seen += os.read(fd, 1000)
    os.write(fd, b"hunter2\n")
    try:
        while b"got" not in seen: seen += os.read(fd, 1000)
        while True:
            more = os.read(fd, 1000)
            if not more: break
            seen += more
    except OSError: pass
    assert b"got 7" in seen and b"hunter2" not in seen, seen
    assert os.waitpid(pid, 0)[1] == 0
out = endless_values.communicate(timeout=60)[0]
assert endless_values.returncode == 1 and "with n = 4 (case " in out and "stopped: it ran for over 10 seconds" in out, out
out = endless.communicate(timeout=60)[0]
assert "stopped: it ran for over 10 seconds" in out and "ok   after" in out and os.listdir("own") == [], out
print("command line ok")
