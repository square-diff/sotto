#!/usr/bin/env python3
"""Which bugs does each language catch? Runs every snippet and prints a markdown table.

  compile  rejected by the compiler
  stops    compiles, but the run stops with an error
  silent   runs to the end with a wrong or unsafe result
  n/a      cannot be written: no snippet (see the comment), or it ran and behaved like the fix
  +warn    the compiler warned but built it anyway

Every snippet has a corrected twin (the same source after the listed replacements) that must
build and exit 0, or this script fails. `-v` prints the first diagnostic of each bad snippet.
SOTTO=path picks the compiler binary."""
import concurrent.futures, os, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
sotto = os.path.abspath(os.environ.get("SOTTO", os.path.join(here, "../target/release/sotto")))
brew = "/opt/homebrew/opt/openjdk/bin/"
# column: main file name, build command (None: interpreted), run command
LANGS = {
    "C": ("main.c", lambda f: ["cc", "-O2", "-Wall", *f, "-o", "out"], ["./out"]),
    "Rust": ("main.rs", lambda f: ["rustc", "--edition=2021", "-Copt-level=3", "main.rs", "-o", "out"], ["./out"]),
    "Swift": ("main.swift", lambda f: ["swiftc", "-O", *f, "-o", "out"], ["./out"]),
    "Java": ("Main.java", lambda f: [brew + "javac", "-d", ".", *f], [brew + "java", "-cp", ".", "Main"]),
    "JS": ("main.js", None, ["node", "main.js"]),
    "Python": ("main.py", None, ["python3", "-B", "main.py"]),
    "Sotto": ("main.sot", lambda f: [sotto, "build", "-o", "out", "main.sot"], ["./out"]),
}
BUGS = []


def bug(name, args=(), same_is_na=False, **snips):
    """snips: column -> (source or {file: source}, [(old, new), ...]). A missing column is n/a.
    same_is_na: the bug shows in the output, so output equal to the fix's means no bug happened."""
    BUGS.append((name, list(args), same_is_na, snips))
    return snips


# ---- 1. overflow. Python: no snippet, its ints are unbounded.
bug("1 integer overflow", ["4000000009"],
C=('''#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  long long price = 4000000007, qty = atoll(argv[1]);
  printf("%lld\\n", price * qty);
}''', [("price * qty", "price + qty")]),
Rust=('''fn main() {
  let price: i64 = 4000000007;
  let qty: i64 = std::env::args().nth(1).unwrap().parse().unwrap();
  println!("{}", price * qty);
}''', [("price * qty", "price + qty")]),
Swift=('''let price = 4000000007
let qty = Int(CommandLine.arguments[1])!
print(price * qty)''', [("price * qty", "price + qty")]),
Java=('''public class Main { public static void main(String[] args) {
  long price = 4000000007L, qty = Long.parseLong(args[0]);
  System.out.println(price * qty);
} }''', [("price * qty", "price + qty")]),
JS=('''const price = 4000000007, qty = Number(process.argv[2]);
console.log(price * qty);''', [("price * qty", "price + qty")]),
Sotto=('''fn main(io: Console, env: Env) {
  let price = 4000000007
  let qty = parse_int(env.args()[0]) ?? panic("arg")
  io.print(str(price * qty))
}''', [("price * qty", "price + qty")]))

# ---- 2. index one past the end
bug("2 index off by one", ["3"],
C=('''#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  int xs[3] = {10, 20, 30};
  int i = atoi(argv[1]);
  printf("%d\\n", xs[i]);
}''', [("xs[i]", "xs[i - 1]")]),
Rust=('''fn main() {
  let xs = vec![10, 20, 30];
  let i: usize = std::env::args().nth(1).unwrap().parse().unwrap();
  println!("{}", xs[i]);
}''', [("xs[i]", "xs[i - 1]")]),
Swift=('''let xs = [10, 20, 30]
let i = Int(CommandLine.arguments[1])!
print(xs[i])''', [("xs[i]", "xs[i - 1]")]),
Java=('''public class Main { public static void main(String[] args) {
  int[] xs = {10, 20, 30};
  int i = Integer.parseInt(args[0]);
  System.out.println(xs[i]);
} }''', [("xs[i]", "xs[i - 1]")]),
JS=('''const xs = [10, 20, 30];
const i = Number(process.argv[2]);
console.log(xs[i]);''', [("xs[i]", "xs[i - 1]")]),
Python=('''import sys
xs = [10, 20, 30]
i = int(sys.argv[1])
print(xs[i])''', [("xs[i]", "xs[i - 1]")]),
Sotto=('''fn main(io: Console, env: Env) {
  let xs = [10, 20, 30]
  let i = parse_int(env.args()[0]) ?? panic("arg")
  io.print(str(xs[i]))
}''', [("xs[i]", "xs[i - 1]")]))

# ---- 3. missing value used directly. An explicit `!` / `.unwrap()` would be "stops", not this.
bug("3 missing value unchecked", ["bob"],
C=('''#include <stdio.h>
#include <string.h>
struct user { const char *name; int age; };
static struct user users[] = {{"alice", 30}};
static struct user *find(const char *n) { return strcmp(users[0].name, n) ? NULL : &users[0]; }
int main(int argc, char **argv) {
  struct user *u = find(argv[1]);
  printf("%d\\n", u->age + 1);
}''', [("u->age + 1", "(u ? u->age : 0) + 1")]),
Rust=('''use std::collections::HashMap;
fn main() {
  let ages = HashMap::from([("alice".to_string(), 30)]);
  let name = std::env::args().nth(1).unwrap();
  println!("{}", ages.get(&name) + 1);
}''', [("ages.get(&name)", "ages.get(&name).unwrap_or(&0)")]),
Swift=('''let ages = ["alice": 30]
let name = CommandLine.arguments[1]
print(ages[name] + 1)''', [("ages[name]", "(ages[name] ?? 0)")]),
Java=('''public class Main { public static void main(String[] args) {
  var ages = java.util.Map.of("alice", 30);
  System.out.println(ages.get(args[0]) + 1);
} }''', [("ages.get(args[0])", "ages.getOrDefault(args[0], 0)")]),
JS=('''const ages = { alice: 30 };
console.log(ages[process.argv[2]] + 1);''', [("ages[process.argv[2]]", "(ages[process.argv[2]] ?? 0)")]),
Python=('''import sys
ages = {"alice": 30}
print(ages.get(sys.argv[1]) + 1)''', [("ages.get(sys.argv[1])", "ages.get(sys.argv[1], 0)")]),
Sotto=('''fn main(io: Console, env: Env) {
  let ages = ["alice": 30]
  let name = env.args()[0]
  io.print(str(ages[name] + 1))
}''', [("ages[name]", "(ages[name] ?? 0)")]))

# ---- 4. no error handling written at all. Deliberately swallowing (catch {}, try?, ?? "")
# is possible and silent in every language, so it would not tell them apart.
bug("4 file read error ignored",
C=('''#include <stdio.h>
int main(void) {
  char line[100] = "";
  FILE *f = fopen("missing.txt", "r");
  fgets(line, sizeof line, f);
  printf("got [%s]\\n", line);
}''', [("fgets(", "if (f) fgets(")]),
Rust=('''fn main() {
  let text = std::fs::read_to_string("missing.txt");
  println!("got {} bytes", text.len());
}''', [('("missing.txt");', '("missing.txt").unwrap_or_default();')]),
Swift=('''import Foundation
let text = String(contentsOfFile: "missing.txt", encoding: .utf8)
print("got \\(text.count) chars")''', [('String(contentsOfFile: "missing.txt", encoding: .utf8)', '(try? String(contentsOfFile: "missing.txt", encoding: .utf8)) ?? ""')]),
Java=('''import java.nio.file.*;
public class Main { public static void main(String[] args) {
  String text = Files.readString(Path.of("missing.txt"));
  System.out.println("got " + text.length());
} }''', [('String text = Files.readString(Path.of("missing.txt"));', 'String text = ""; try { text = Files.readString(Path.of("missing.txt")); } catch (java.io.IOException e) {}')]),
JS=('''const fs = require("fs");
const text = fs.readFileSync("missing.txt", "utf8");
console.log("got", text.length);''', [('const text = fs.readFileSync("missing.txt", "utf8");', 'let text = ""; try { text = fs.readFileSync("missing.txt", "utf8"); } catch {}')]),
Python=('''text = open("missing.txt").read()
print("got", len(text))''', [('text = open("missing.txt").read()', 'try:\n    text = open("missing.txt").read()\nexcept OSError:\n    text = ""')]),
Sotto=('''fn main(io: Console, fs: Files) {
  let text = fs.read("missing.txt")
  io.print("got {text.len()}")
}''', [('fs.read("missing.txt")', 'fs.read("missing.txt") ?? ""')]))

# ---- 5. new case Blue. Java: modern switch expression (a classic switch statement would be silent).
# Python is 3.9 here (no match), so an if/elif chain.
bug("5 forgotten enum case",
C=('''#include <stdio.h>
enum color { RED, GREEN, BLUE };
static const char *name(enum color c) {
  switch (c) {
    case RED: return "red";
    case GREEN: return "green";
  }
  return "";
}
int main(void) { printf("[%s]\\n", name(BLUE)); }''', [('case RED:', 'case BLUE: return "blue";\n    case RED:')]),
Rust=('''#[allow(dead_code)]
enum Color { Red, Green, Blue }
fn name(c: Color) -> &'static str {
  match c {
    Color::Red => "red",
    Color::Green => "green",
  }
}
fn main() { println!("[{}]", name(Color::Blue)); }''', [('Color::Red => "red",', 'Color::Red => "red",\n    Color::Blue => "blue",')]),
Swift=('''enum Color { case red, green, blue }
func name(_ c: Color) -> String {
  switch c {
  case .red: return "red"
  case .green: return "green"
  }
}
print("[\\(name(.blue))]")''', [('case .red:', 'case .blue: return "blue"\n  case .red:')]),
Java=('''public class Main {
  enum Color { RED, GREEN, BLUE }
  static String name(Color c) {
    return switch (c) {
      case RED -> "red";
      case GREEN -> "green";
    };
  }
  public static void main(String[] args) { System.out.println("[" + name(Color.BLUE) + "]"); }
}''', [('case RED ->', 'case BLUE -> "blue";\n      case RED ->')]),
JS=('''const Color = Object.freeze({ Red: 0, Green: 1, Blue: 2 });
function name(c) {
  switch (c) {
    case Color.Red: return "red";
    case Color.Green: return "green";
  }
}
console.log(`[${name(Color.Blue)}]`);''', [('case Color.Red:', 'case Color.Blue: return "blue";\n    case Color.Red:')]),
Python=('''from enum import Enum
Color = Enum("Color", "RED GREEN BLUE")
def name(c):
    if c == Color.RED:
        return "red"
    elif c == Color.GREEN:
        return "green"
print("[%s]" % name(Color.BLUE))''', [('    elif c == Color.GREEN:', '    elif c == Color.BLUE:\n        return "blue"\n    elif c == Color.GREEN:')]),
Sotto=('''enum Color { Red, Green, Blue }
fn name(c: Color) -> str {
  match c {
    Red => return "red"
    Green => return "green"
  }
}
fn main(io: Console) { io.print("[{name(Color.Blue)}]") }''', [('    Red =>', '    Blue => return "blue"\n    Red =>')]))

# ---- 6. second name meant to be a copy. Swift and Sotto lists are values: they run like the fix.
bug("6 alias instead of copy", same_is_na=True,
C=('''#include <stdio.h>
#include <string.h>
int main(void) {
  int a[3] = {1, 2, 3};
  int *b = a;
  b[0] = 99;
  printf("%d\\n", a[0]);
}''', [("int *b = a;", "int b[3]; memcpy(b, a, sizeof a);")]),
Rust=('''fn main() {
  let a = vec![1, 2, 3];
  let mut b = a;
  b[0] = 99;
  println!("{} {}", a[0], b[0]);
}''', [("b = a;", "b = a.clone();")]),
Swift=('''let a = [1, 2, 3]
var b = a
b[0] = 99
print(a[0])''', [("var b = a", "var b = Array(a)")]),
Java=('''import java.util.*;
public class Main { public static void main(String[] args) {
  var a = new ArrayList<>(List.of(1, 2, 3));
  var b = a;
  b.set(0, 99);
  System.out.println(a.get(0));
} }''', [("var b = a;", "var b = new ArrayList<>(a);")]),
JS=('''const a = [1, 2, 3];
const b = a;
b[0] = 99;
console.log(a[0]);''', [("b = a;", "b = [...a];")]),
Python=('''a = [1, 2, 3]
b = a
b[0] = 99
print(a[0])''', [("b = a\n", "b = list(a)\n")]),
Sotto=('''fn main(io: Console) {
  let a = [1, 2, 3]
  var b = a
  b[0] = 99
  io.print("{a[0]} {b[0]}")
}''', [("var b = a", "var b = a[0..a.len()]")]))

# ---- 7. password from the environment ends up in a log line. Sotto's env.secret is the
# documented way to read one; row 7b is what happens if the author tries env.get instead.
leak = bug("7 password logged",
C=('''#include <stdio.h>
#include <stdlib.h>
int main(void) {
  const char *user = "ann", *password = getenv("DB_PASSWORD");
  if (!password) return 1;
  printf("connect %s %s\\n", user, password);
}''', [("user, password);", "user, user);")]),
Rust=('''fn main() {
  let user = "ann";
  let password = std::env::var("DB_PASSWORD").unwrap();
  println!("connect {} {}", user, password);
}''', [("user, password);", "user, user);")]),
Swift=('''import Foundation
let user = "ann"
let password = ProcessInfo.processInfo.environment["DB_PASSWORD"]!
print("connect \\(user) \\(password)")''', [("\\(password)", "\\(user)")]),
Java=('''public class Main { public static void main(String[] args) {
  String user = "ann", password = System.getenv("DB_PASSWORD");
  System.out.println("connect " + user + " " + password);
} }''', [('" " + password', '" " + user')]),
JS=('''const user = "ann", password = process.env.DB_PASSWORD;
console.log("connect", user, password);''', [("user, password);", "user, user);")]),
Python=('''import os
user = "ann"
password = os.environ["DB_PASSWORD"]
print("connect", user, password)''', [("user, password)", "user, user)")]),
Sotto=('''fn main(io: Console, env: Env) {
  let user = "ann"
  let password = env.secret("DB_PASSWORD") ?? panic("unset")
  io.print("connect {user} {password}")
}''', [("{password}", "{user}")]))
bug("7b same, Sotto using env.get", **dict(leak, Sotto=(
    leak["Sotto"][0].replace("env.secret", "env.get"), [("env.get", "env.secret")] + leak["Sotto"][1])))

# ---- 8. ordinary == on a key. The leak is timing, so it is not visible in the output:
# finishing at all counts as silent. Sotto rejects branching on a secret comparison.
timing = bug("8 early-exit secret compare", ["guess"],
C=('''#include <stdio.h>
#include <stdlib.h>
#include <string.h>
__attribute__((unused)) static int same(const char *a, const char *b) {
  size_t n = strlen(b); unsigned char d = strlen(a) != n;
  for (size_t i = 0; i < n && a[i]; i++) d |= a[i] ^ b[i];
  return !d;
}
int main(int argc, char **argv) {
  const char *key = getenv("API_KEY");
  if (!key) return 1;
  puts(strcmp(argv[1], key) == 0 ? "yes" : "no");
}''', [("strcmp(argv[1], key) == 0", "same(argv[1], key)")]),
Rust=('''#[allow(dead_code)]
fn same(a: &str, b: &str) -> bool {
  a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}
fn main() {
  let key = std::env::var("API_KEY").unwrap();
  let given = std::env::args().nth(1).unwrap();
  println!("{}", if given == key { "yes" } else { "no" });
}''', [("given == key", "same(&given, &key)")]),
Swift=('''import Foundation
func same(_ a: String, _ b: String) -> Bool {
  a.utf8.count == b.utf8.count && zip(a.utf8, b.utf8).reduce(0) { $0 | ($1.0 ^ $1.1) } == 0
}
let key = ProcessInfo.processInfo.environment["API_KEY"]!
let given = CommandLine.arguments[1]
print(given == key ? "yes" : "no")''', [("given == key", "same(given, key)")]),
Java=('''public class Main { public static void main(String[] args) {
  String key = System.getenv("API_KEY");
  System.out.println(args[0].equals(key) ? "yes" : "no");
} }''', [("args[0].equals(key)", "java.security.MessageDigest.isEqual(args[0].getBytes(), key.getBytes())")]),
JS=('''const crypto = require("crypto");
const same = (a, b) => a.length === b.length && crypto.timingSafeEqual(Buffer.from(a), Buffer.from(b));
const key = process.env.API_KEY, given = process.argv[2];
console.log(given === key ? "yes" : "no");''', [("given === key ?", "same(given, key) ?")]),
Python=('''import hmac, os, sys
key = os.environ["API_KEY"]
print("yes" if sys.argv[1] == key else "no")''', [("sys.argv[1] == key", "hmac.compare_digest(sys.argv[1], key)")]),
Sotto=('''fn main(io: Console, env: Env, d: Declassify) {
  let key = env.secret("API_KEY") ?? panic("unset")
  let given: secret str = env.args()[0]
  if given == key { io.print("yes") } else { io.print("no") }
}''', [("if given == key", "if d.reveal(given == key)")]))
bug("8b same, Sotto key in plain str", ["guess"], **dict(timing, Sotto=('''fn main(io: Console, env: Env) {
  let key = env.get("API_KEY") ?? panic("unset")
  if env.args()[0] == key { io.print("yes") } else { io.print("no") }
}''', [("env: Env)", "env: Env, d: Declassify)"), ("env.get", "env.secret"),
                                   ("env.args()[0] == key", "d.reveal(env.args()[0] == key)")])))

# ---- 9. a helper nobody gave anything to reads the environment. The fix passes it in.
bug("9 helper reads env uninvited",
C=({"main.c": '''#include <stdio.h>
const char *region(void);
int main(void) { puts(region()); }''',
    "helper.c": '''#include <stdlib.h>
const char *region(void) { const char *k = getenv("API_KEY"); return k ? k : ""; }'''},
   [("region(void);", "region(const char *);"), ("puts(region())", 'puts(region("eu"))'),
    ('region(void) { const char *k = getenv("API_KEY");', 'region(const char *k) {')]),
Rust=({"main.rs": '''mod helper;
fn main() { println!("{}", helper::region()); }''',
       "helper.rs": '''pub fn region() -> String { std::env::var("API_KEY").unwrap_or_default() }'''},
      [("helper::region()", 'helper::region("eu")'),
       ('region() -> String { std::env::var("API_KEY").unwrap_or_default() }', "region(k: &str) -> String { k.to_string() }")]),
Swift=({"main.swift": "print(region())",
        "helper.swift": '''import Foundation
func region() -> String { ProcessInfo.processInfo.environment["API_KEY"] ?? "" }'''},
       [("print(region())", 'print(region("eu"))'),
        ('region() -> String { ProcessInfo.processInfo.environment["API_KEY"] ?? "" }', "region(_ k: String) -> String { k }")]),
Java=({"Main.java": "public class Main { public static void main(String[] a) { System.out.println(Helper.region()); } }",
       "Helper.java": 'class Helper { static String region() { return System.getenv("API_KEY"); } }'},
      [("Helper.region()", 'Helper.region("eu")'),
       ('region() { return System.getenv("API_KEY"); }', "region(String k) { return k; }")]),
JS=({"main.js": 'console.log(require("./helper").region());',
     "helper.js": "exports.region = () => process.env.API_KEY;"},
    [(".region());", '.region("eu"));'), ("() => process.env.API_KEY", "(k) => k")]),
Python=({"main.py": "import helper\nprint(helper.region())",
         "helper.py": 'import os\ndef region():\n    return os.environ.get("API_KEY")'},
        [("helper.region()", 'helper.region("eu")'),
         ('region():\n    return os.environ.get("API_KEY")', "region(k):\n    return k")]),
Sotto=({"main.sot": '''use "helper.sot" as h
fn main(io: Console) { io.print(h.region()) }''',
        "helper.sot": 'fn region() -> str { return env.get("API_KEY") ?? "" }'},
       [("h.region()", 'h.region("eu")'), ('region() -> str { return env.get("API_KEY") ?? "" }', "region(k: str) -> str { return k }")]))

# ---- 10. reference to an element, list grows, write through the reference.
# Swift and Sotto: no snippet, there are no references to list elements (the copy is row 12).
# Java/JS/Python objects do not move, so they run like the fix.
bug("10 stale element reference", same_is_na=True,
C=('''#include <stdio.h>
#include <stdlib.h>
struct item { int n; };
int main(void) {
  struct item *v = calloc(1, sizeof *v);
  struct item *first = &v[0];
  v = realloc(v, 100000 * sizeof *v);
  first->n += 1;
  printf("%d\\n", v[0].n);
}''', [("first->n += 1", "v[0].n += 1")]),
Rust=('''struct Item { n: i64 }
fn main() {
  let mut v = vec![Item { n: 0 }];
  let first = &mut v[0];
  for _ in 0..1000 { v.push(Item { n: 0 }); }
  first.n += 1;
  println!("{}", v[0].n);
}''', [("first.n += 1", "v[0].n += 1")]),
Java=('''import java.util.*;
public class Main {
  static class Item { int n; }
  public static void main(String[] args) {
    var v = new ArrayList<>(List.of(new Item()));
    var first = v.get(0);
    for (int i = 0; i < 1000; i++) v.add(new Item());
    first.n += 1;
    System.out.println(v.get(0).n);
  }
}''', [("first.n += 1", "v.get(0).n += 1")]),
JS=('''const v = [{ n: 0 }];
const first = v[0];
for (let i = 0; i < 1000; i++) v.push({ n: 0 });
first.n += 1;
console.log(v[0].n);''', [("first.n += 1", "v[0].n += 1")]),
Python=('''class Item:
    n = 0
v = [Item()]
first = v[0]
for _ in range(1000):
    v.append(Item())
first.n += 1
print(v[0].n)''', [("first.n += 1", "v[0].n += 1")]))

# ---- 11. never assigned on one path
bug("11 unassigned on one path", ["500"],
C=('''#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  int total = atoi(argv[1]), fee;
  if (total < 100) fee = 5;
  printf("%d\\n", total + fee);
}''', [("fee;", "fee = 0;")]),
Rust=('''fn main() {
  let total: i64 = std::env::args().nth(1).unwrap().parse().unwrap();
  let fee: i64;
  if total < 100 { fee = 5; }
  println!("{}", total + fee);
}''', [("fee = 5; }", "fee = 5; } else { fee = 0; }")]),
Swift=('''let total = Int(CommandLine.arguments[1])!
let fee: Int
if total < 100 { fee = 5 }
print(total + fee)''', [("fee = 5 }", "fee = 5 } else { fee = 0 }")]),
Java=('''public class Main { public static void main(String[] args) {
  int total = Integer.parseInt(args[0]), fee;
  if (total < 100) fee = 5;
  System.out.println(total + fee);
} }''', [("fee;", "fee = 0;")]),
JS=('''const total = Number(process.argv[2]);
let fee;
if (total < 100) fee = 5;
console.log(total + fee);''', [("let fee;", "let fee = 0;")]),
Python=('''import sys
def charge(total):
    if total < 100:
        fee = 5
    return total + fee
print(charge(int(sys.argv[1])))''', [("    if total", "    fee = 0\n    if total")]),
Sotto=('''fn main(io: Console, env: Env) {
  let total = parse_int(env.args()[0]) ?? panic("arg")
  var fee: int
  if total < 100 { fee = 5 }
  io.print(str(total + fee))
}''', [("var fee: int", "var fee: int = 0")]))

# ---- 12. Sotto loses: update through a second name that was meant to be the element itself.
# The mirror image of row 6: value semantics quietly drop the write.
bug("12 update lands in a copy", same_is_na=True,
C=('''#include <stdio.h>
struct item { char name[8]; int n; };
int main(void) {
  struct item v[1] = {{"tea", 0}};
  struct item first = v[0];
  first.n += 1;
  printf("%d\\n", v[0].n);
}''', [("first.n += 1", "v[0].n += 1")]),
Rust=('''struct Item { name: String, n: i64 }
fn main() {
  let mut v = vec![Item { name: "tea".to_string(), n: 0 }];
  let mut first = v[0];
  first.n += 1;
  println!("{} {}", v[0].name, v[0].n);
}''', [("let mut first = v[0];", "let first = &mut v[0];")]),
Swift=('''struct Item { var n: Int }
var v = [Item(n: 0)]
var first = v[0]
first.n += 1
print(v[0].n)''', [("first.n += 1", "v[0].n += 1")]),
Java=('''public class Main {
  static class Item { int n; }
  public static void main(String[] args) {
    Item[] v = { new Item() };
    Item first = v[0];
    first.n += 1;
    System.out.println(v[0].n);
  }
}''', [("first.n += 1", "v[0].n += 1")]),
JS=('''const v = [{ n: 0 }];
const first = v[0];
first.n += 1;
console.log(v[0].n);''', [("first.n += 1", "v[0].n += 1")]),
Python=('''class Item:
    n = 0
v = [Item()]
first = v[0]
first.n += 1
print(v[0].n)''', [("first.n += 1", "v[0].n += 1")]),
Sotto=('''struct Item { n: int }
fn main(io: Console) {
  var v = [Item(n: 0)]
  var first = v[0]
  first.n += 1
  io.print(str(v[0].n))
}''', [("first.n += 1", "v[0].n += 1")]))

# ---- 13. Sotto loses: push work onto the list being looped over, expecting it to be visited.
bug("13 push while iterating", same_is_na=True,
C=('''#include <stdio.h>
int main(void) {
  int q[10] = {1}, len = 1, sum = 0;
  for (int i = 0, n = len; i < n; i++) {
    sum += q[i];
    if (q[i] < 5) q[len++] = q[i] + 1;
  }
  printf("%d\\n", sum);
}''', [("i < n;", "i < len;")]),
Rust=('''fn main() {
  let mut q = vec![1];
  let mut sum = 0;
  for &x in &q {
    sum += x;
    if x < 5 { q.push(x + 1); }
  }
  println!("{}", sum);
}''', [("for &x in &q {", "let mut i = 0;\n  while i < q.len() {\n    let x = q[i]; i += 1;")]),
Swift=('''var q = [1]
var sum = 0
for x in q {
  sum += x
  if x < 5 { q.append(x + 1) }
}
print(sum)''', [("for x in q {", "var i = 0\nwhile i < q.count {\n  let x = q[i]; i += 1")]),
Java=('''import java.util.*;
public class Main { public static void main(String[] args) {
  var q = new ArrayList<>(List.of(1));
  int sum = 0;
  for (int x : q) {
    sum += x;
    if (x < 5) q.add(x + 1);
  }
  System.out.println(sum);
} }''', [("for (int x : q) {", "for (int i = 0; i < q.size(); i++) {\n    int x = q.get(i);")]),
JS=('''const q = [1];
let sum = 0;
for (const x of q) {
  sum += x;
  if (x < 5) q.push(x + 1);
}
console.log(sum);''', [("for (const x of q) {", "for (let i = 0; i < q.length; i++) {\n  const x = q[i];")]),
Python=('''q = [1]
total = 0
for x in q:
    total += x
    if x < 5:
        q.append(x + 1)
print(total)''', [("for x in q:", "i = 0\nwhile i < len(q):\n    x = q[i]\n    i += 1")]),
Sotto=('''fn main(io: Console) {
  var q = [1]
  var sum = 0
  for x in q {
    sum += x
    if x < 5 { q.push(x + 1) }
  }
  io.print(str(sum))
}''', [("for x in q {", "var i = 0\n  while i < q.len() {\n    let x = q[i]\n    i += 1")]))


def execute(lang, files, args):
    """-> (built, exit code, stdout, diagnostics)"""
    _, build, run = LANGS[lang]
    env = dict(os.environ, DB_PASSWORD="hunter2", API_KEY="k-123")
    with tempfile.TemporaryDirectory() as d:
        for name, text in files.items():
            with open(os.path.join(d, name), "w") as f:
                f.write(text + "\n")
        def sh(cmd):
            return subprocess.run(cmd, cwd=d, env=env, capture_output=True, timeout=120,
                                  text=True, errors="replace", stdin=subprocess.DEVNULL)
        diag = ""
        if build:
            b = sh(build(list(files)))
            diag = b.stdout + b.stderr
            if b.returncode:
                return False, b.returncode, "", diag
        r = sh(run + args)
        return True, r.returncode, r.stdout, diag if "warning" in diag else r.stderr


def check(job):
    (name, args, same_is_na, snips), lang = job
    src, fix = snips[lang]
    bad = dict(src) if isinstance(src, dict) else {LANGS[lang][0]: src}
    good = dict(bad)
    for old, new in fix:
        assert any(old in t for t in good.values()), (name, lang, "fix does not apply", old)
        good = {f: t.replace(old, new) for f, t in good.items()}
    built, code, out, diag = execute(lang, good, args)
    error = None
    if not built or code:
        error = "%s / %s: corrected twin failed (%d)\n%s" % (name, lang, code, diag)
    b_built, b_code, b_out, b_diag = execute(lang, bad, args)
    if not b_built:
        cell = "compile"
    else:
        cell = "stops" if b_code else "n/a" if same_is_na and b_out == out else "silent"
        if "warning" in b_diag:
            cell += " +warn"
    return cell, error, b_diag


jobs = [(b, lang) for b in BUGS for lang in LANGS if lang in b[3]]
with concurrent.futures.ThreadPoolExecutor(6) as pool:
    results = {(j[0][0], j[1]): r for j, r in zip(jobs, pool.map(check, jobs))}

print("| bug | " + " | ".join(LANGS) + " |")
print("|---" * (len(LANGS) + 1) + "|")
for b in BUGS:
    print("| %s | %s |" % (b[0], " | ".join(results.get((b[0], l), ("n/a",))[0] for l in LANGS)))
if "-v" in sys.argv:
    for (name, lang), (cell, _, diag) in results.items():
        lines = [l for l in diag.splitlines() if "error" in l or "warning" in l or "rror:" in l or "trap" in l]
        print("%s / %s: %s: %s" % (name, lang, cell, lines[0][-150:] if lines else ""))
errors = [r[1] for r in results.values() if r[1]]
if errors:
    sys.exit("\nTABLE NOT TRUSTWORTHY:\n" + "\n".join(errors))
