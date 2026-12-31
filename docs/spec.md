# Sotto language reference, version 0.9

Sotto is a small, statically typed language that compiles to native code. It is meant for code
that agents write and experienced developers review: the syntax is familiar, there is one way to
do each thing, and a signature tells you what a function can touch. Source files are UTF-8 and end
in `.sot`. For one page that covers the whole language, run `sotto guide`.

Its goals, and the mechanism behind each:

| Goal | Mechanism |
|---|---|
| Fast | Compiles ahead of time to C, then to machine code. Reference counting, no garbage collector pauses. |
| Reliable | No null, no exceptions, no uninitialised data. Overflow and bad indexes stop the program with a location. Errors are values that must be handled. |
| Secure | Memory safe, with no `unsafe` and no foreign calls. Code can only touch the outside world through capabilities handed down from `main`. |
| Agent-ready | One-page guide built into the compiler, all type errors reported at once with suggested fixes, JSON output, and `--allow` to cap what generated code may touch. |
| Private | `secret` types. A secret cannot be printed, stored in public data, branched on or used as an index until code holding `Declassify` reveals it. |

## 1. Lexical rules

- Comments run from `//` to the end of the line.
- The characters that change the direction of text, U+202A to U+202E and U+2066 to U+2069, are refused everywhere, because code could look different from what it does. In a string, write their bytes with `\x`.
- A newline ends a statement when the last token could end one (a name, literal, `)`, `]`, `}`, `?`, `!`, `return`, `break`, `continue`, the `>` of a type). Newlines inside `(...)` and `[...]` are ignored. `;` also ends a statement. So a binary operator goes at the end of a line, never at the start of the next.
- `else` may follow the `}` on the same line or start a new one.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`. `_` alone discards a value.
- Integers: `42`, `1_000`, `0xff`. Floats need digits on both sides of the dot: `1.5`, `2.0e-3`. Byte literals: `'a'` is the int 97.
- Strings: `"..."` with escapes `\n \t \r \0 \\ \" \' \xHH`. A string may not contain a raw newline. `{expr}` interpolates; strings in `expr` are written `"..."` or `\"...\"`; `{{` and `}}` are literal braces.
- Raw strings: in `r"..."` every character stands for itself, so there are no escapes and no interpolation. It ends at the next `"`. For text with quotes, put the same number of `#` before and after: `r#"{"id": 1}"#` ends at `"#`. A raw string may not contain a newline either.
- Keywords: `fn struct enum const use as test let var mut if else while for in match return break continue assert true false secret requires ensures invariant prove`.

## 2. Types

| Type | Meaning |
|---|---|
| `int` | 64-bit signed integer |
| `float` | 64-bit IEEE float |
| `bool` | `true` or `false` |
| `str` | immutable byte string, UTF-8 by convention |
| `void` | no value; only as a return type or in `void!` |
| `[T]` | growable array |
| `[K: V]` | hash map, iterated in insertion order; `K` is `int` or `str` |
| `fn(A, B) -> C` | a function (section 3) |
| `T?` | optional: `some(x)` or `none` |
| `T!` | result: `ok(x)` or `err(message, kind)`; the message is a `str`, the kind an `ErrorKind` |
| `ErrorKind` | built-in enum of error kinds (section 10), unless the module has its own |
| `secret T` | secret value of any type but a capability; `secret [T]` is the same type as `[secret T]` |
| `Name` | struct or enum; `alias.Name` from an imported module |
| `Name<A, B>` | generic struct (section 3) |
| `Console Files Net Run Env Clock Random Declassify` | capabilities (section 8) |
| `Response Request` | structs that go with `Net`, unless the module has its own |
| `Exit Start` | structs that go with `Run`, unless the module has its own |

`secret` binds tighter than `?` and `!`: `secret str?` is an optional secret string.

All types are values. Assigning, passing or returning behaves as a copy; changing one copy never changes another. Copies are shared until written to, so they are cheap. There are no references and no reference cycles.

There are no implicit conversions except `T` to `secret T`. It works for whole arrays (`[int]` to `[secret int]`), but not inside other types (`int?` does not become `secret int?`) or for a `mut` argument.

## 3. Declarations

```
use "lib/shapes.sot" as shapes     // path relative to this file
use "std/sha256" as sha            // module shipped with the compiler

const LIMIT = 100                  // literals only (int, float, bool, str; may be negated)

struct Point { x: int, y: int }
enum Shape { Circle(float), Rect(float, float), Empty }

fn area(s: Shape) -> float { ... }   // no arrow means void
fn bump(xs: mut [int]) { ... }       // may change the caller's variable

test "area of empty" { assert area(Shape.Empty) == 0.0 }
test "uses secrets" (d: Declassify) { ... }
```

Module files must live in or below the directory of the file being compiled.

### Tests

`sotto test` runs the tests of the file it is given and of every module that it imports, except those of the standard library. With a text after the file it runs only those with that text in their name, and exits with 1 if there are none. Each test is a process of its own, and fails when it runs for over 10 seconds. It may take any capability, each at most once:

| | In a test |
|---|---|
| `Files` | confined, as if by `only`, to an empty directory that is removed after the run |
| `Net` | never connects. `net.reply(r)` adds a `Response!` to the replies; each request takes the next one, `ok` or `err`, and stops the test if there is none. All other rules of `Net` apply, and a request that they refuse takes no reply. Each redirect that `get` follows takes one. `net.sent()` gives the requests that took a reply, as `[Request]` with `Request { method: str, url: str, headers: [str: str], body: str }`. Header names are in lower case, and those of `with_header` are included. |
| `Run` | never starts anything, on any system. `run.reply(r)` adds an `Exit!` to the replies, which each `start` takes in order, as with `Net`. `only` takes any name. `run.started()` gives what took a reply, as `[Start]` with `Start { program: str, args: [str], input: str, env: [str: str] }`. |
| `Clock` | stands still, except that `sleep` moves it at once. `now()` starts at 2026-01-01 00:00 UTC, `ticks()` at 0. |
| `Console` | `io.printed()` gives what `print` and `write` have written so far. Reading finds the end of the input. |
| `Env` | has no variables and no arguments but those from `env.set(name, value)` and `env.set_args([str])` |
| `Random`, `Declassify` | as in a program |

A test can also take values: `test "sum" (a: int, b: int) { ... }`. It then runs for 1000 cases, each with other values, and stops at the first that fails. That one is printed after the error, like `with a = 12, b = -3 (case 40 of 1000)`.

- The type can be any that `==` compares, so nothing with a secret, a result, a function or a capability inside. A struct with a `private` field can only be made by tests of its own module, and an enum must have a value that ends. No parameter of a test can be `mut`.
- The values are the same in every run. In the first 500 cases they grow from `0`, `""` and `[]` to numbers up to 20 and texts of up to 20 characters; arrays and maps have at most 10 entries, and fewer inside others. In the other 500 about one number in four can be of any size, the smallest and largest `int` included, and texts can have characters outside ASCII. A text is always valid UTF-8, and a float never infinite or NaN.
- To skip values, `return`. Nothing tells how many cases were skipped, so a condition that is rarely true, such as `a == b * 1000`, tests little. Make such values from others instead.
- Capabilities can be taken too, and are new in each case: an empty directory, no replies, a clock at its start. `Random` gives other numbers in every run, so a failure that depends on it may not come back.
- The 10 seconds are for all cases together.

`reply`, `sent`, `started`, `printed`, `set` and `set_args` are errors anywhere but directly in the body of a `test`. On macOS the kernel also keeps a test from the network and from files outside its directory.

Declarations may appear in any order. Fields and variants are separated by commas or newlines. Every top-level name in a module must be unique, and may not reuse a built-in type or function name. A struct may not exceed 64 KB, not counting what its strings, arrays, maps and enums point to. It may not contain itself directly or through `?`, `!` or another struct; go through an array, a map or an enum. Everything in a module can be used by its importers, except what is `private`:

```
private const LIMIT = 100
private fn check(n: int) -> bool { return n <= LIMIT }
struct Account { owner: str, private balance: int }
```

`private` goes before `fn`, `struct`, `enum`, `interface`, `const` or a field of a struct. Other modules cannot name a private definition, nor read, change or give a private field. So only its own module can make a struct that has one. They can still hold, pass on and compare such values, and `match` on an enum with a private name that a function gave them. Contracts and tests of the module itself see everything. `private` is not a keyword, so it can also be a name.

### Methods

```
account.deposit(500)            // bank.deposit(mut account, 500)
io.print(account.owner_text())  // bank.owner_text(account)
Shape.Circle(2.0).area()        // area(Shape.Circle(2.0))
```

- `x.f(a)` on a struct or an enum calls the function `f` of the module that defines the type, with `x` as its first argument. It is the same call in every way: the same checks, contracts, proofs and lines in `sotto audit`.
- `f` is a method if its first parameter has that type, also as `mut` or `secret`. Nothing else has to be declared. A function of another module that takes the type is not one, and `private` functions are methods only inside their module. `ErrorKind` has none.
- If the first parameter is `mut`, `x` must be a `var` or part of one. It is changed without a `mut` at the call, as with `xs.push(v)`, the call must stand alone, and the other arguments cannot use `x`.
- A field that holds a function goes before a method of the same name.
- There are no classes and no inheritance: the type of `x` alone tells which function runs.

### Generic functions

```
fn index_of<T>(xs: [T], x: T) -> int? {
  for i in 0..xs.len() { if xs[i] == x { return some(i) } }
  return none
}
let at = index_of(["a", "b"], "b")   // T is str
```

- The arguments of a call tell what each type parameter is, from left to right. An argument without a type of its own, like `[]` or `none`, tells nothing. What they leave open, the type that is wanted from the call tells, as in `let xs: [int] = empty()`. So each type parameter must be in the type of a parameter or of the result. Types cannot be given at the call.
- A type parameter stands for any type that `==` can compare. So it cannot be or hold a secret, a result, a function or a capability. It cannot be the key of a map.
- The body is checked once, where it is written, and must work for every such type. A value of type `T` can be stored, passed on and compared with `==` and `!=`. With an interface it can do more.
- The compiler makes a version for each type in use, up to 100 for one function, so a generic function is as fast as one written by hand. `sotto prove` counts a check as proved if it is proved in every version.
- `sort_by` does not take a generic function, and `main` cannot be one.

### Generic structs

```
struct Queue<T> { private items: [T], private head: int }

fn new<T>() -> Queue<T> { return Queue(items: [], head: 0) }
fn add<T>(q: mut Queue<T>, x: T) { q.items.push(x) }

var q: Queue<str> = new()
q.add("a")
let p = Pair(a: 1, b: "x")   // Pair<int, str>
```

- In a type, a generic struct is always written with its types: `Queue<int>`, `queue.Queue<[str]>`, `Queue<T>` in a generic function. `Queue<int>` and `Queue<str>` are different types.
- Where one is made, the types are left out. The fields tell what they are, and else the type that is wanted, as for generic functions.
- What can stand for a type parameter is the same as for generic functions, and each must be used in a field. The struct can have other fields of any type, such as a `secret str` or a capability.
- Functions of its module that take one first are its methods. One that takes a `Queue<int>` can only be called on that.
- It can hold itself through an array, a map or an enum, like `struct Tree<T> { value: T, kids: [Tree<T>] }`. One struct can be used for up to 1000 types, counting those in generic functions.
- Enums cannot be generic.

### Interfaces

```
interface Priced { fn price(x: Self) -> int }

fn total<T: Priced>(xs: [T]) -> int {
  var sum = 0
  for x in xs { sum += x.price() }
  return sum
}

fn largest<T: Ordered>(xs: [T]) -> T? { ... if best.before(x) { best = x } ... }
```

- `<T: Priced>` lets a generic function call what the interface lists, as methods of `T`. `Self` is the type that fits, and the first parameter of each function must be one.
- A type fits if the module that defines it has each of these functions, not `private`, with exactly these types and without a `requires` or `mut`. Nothing says so at the type; if it does not fit, the error at the call tells what is missing. The names of the parameters do not matter.
- A type with a field of that name that holds a function does not fit, because the field goes first.
- For a generic struct the function can be generic too, and ask for an interface itself: with `fn before<T: Ordered>(a: Box<T>, b: Box<T>) -> bool`, a `Box<int>` fits `Ordered`.
- `Ordered` is built in, unless the module has its own. It is `interface Ordered { fn before(a: Self, b: Self) -> bool }`. `int`, `float` and `str` have `before`, which is `<`; they fit no interface that asks for more. `<` itself never calls a function.
- The compiler makes a version for each type, so such a call costs the same as any other, and it is known which function runs.
- An interface is not a type, so there are no values or lists of different types that fit it. Use an enum.
- A function in an interface cannot take or give a capability, so what `sotto audit` shows is complete.
- A type parameter has one interface at most. Those of a struct have none; its functions can ask for one. `interface` and `Self` are not keywords, so they can also be names.

### Function values

```
fn is_open(o: Order) -> bool { return o.open }
fn keep<T>(xs: [T], wanted: fn(T) -> bool) -> [T] { ... if wanted(x) { out.push(x) } ... }
struct Rule { name: str, holds: fn(Order) -> bool }

keep(orders, is_open)
rule.holds(order)
let table = ["add": add, "mul": mul]         // [str: fn(int, int) -> int]
```

- The name of a function, without a call, is a value of the type `fn(A, B) -> C`. It can be passed, stored, returned and called. `fn(A)` gives nothing back, and `(fn(A) -> B)?` is an optional function.
- It holds nothing but the function. There are no closures and no functions inside functions.
- A function that takes a capability cannot be a value. So a function value can only compute, and what `sotto audit` shows is complete.
- A function that is generic, has a `mut` parameter or a `requires`, or is built in cannot be a value either.
- The types must match exactly, also in what is secret: `fn(secret str) -> secret str` is not a `fn(secret str) -> str`. A function cannot be secret, and one from a field of a secret struct cannot be called.
- Function values cannot be compared, printed or called in a contract. The `ensures` of a function is not known when it is called as a value.

## 4. Statements

```
let x = 1                 // cannot be reassigned or changed
var y: [int] = []         // can
y = [1, 2]
y[0] = 5
p.x += 1                  // += -= *= /= %=
if a { } else if b { } else { }   // `else` may start a new line
let z = if a { 1 } else { 2 }     // a value: one expression per branch, `else` needed
while cond { }
for i in 0..10 { }        // 0 to 9
for x in xs { }           // array
for k, v in m { }         // map
match e { some(x) => f(x), none => return }   // arms: a block or one statement; commas and new lines are optional
let n = match e { some(x) => x, none => 0 }   // a value: one expression per arm
return x
break
continue
assert cond               // always checked; a failed comparison prints both sides, up to about 1000 bytes each
```

- Conditions must be `bool`, with no parentheses needed.
- A name may not be declared twice in one block. Inner blocks may shadow.
- Loop variables and match bindings cannot be changed.
- `for` walks the collection as it was when the loop started. Pushing to that same collection inside the loop is an error.
- A `var` that is changed but never read is an error: the change would be lost.
- An expression can stand alone as a statement only if its type is `void`, or if it is `xs.pop()` or `m.remove(k)`. Use `let _ = f()` to discard a value on purpose.
- A function with a return type must return on every path. That includes `void!`, which ends with `return ok()`.
- In an assignment the right side is evaluated first, then the indexes in the target.
- The bounds of a range are evaluated once.

### match

```
match shape {
  Circle(r) => { ... }
  Rect(w, _) => return w
  _ => { }
}
match opt { some(x) => { } none => { } }
match res { ok(x) => { } err(msg) => { } }          // or err(msg, kind)
```

Works on enums, optionals, results, `int` and `str`. Each arm is a block or one statement. Arms are separated by newlines, and must cover every case or end with `_`. A payload variant must bind every field, except that `err` may leave out the kind. For `void!`, write `ok => ...`.

For an `int` or a `str` the patterns are literals:

```
match args[0] {
  "add" | "new" => add(args)
  HELP | "-h" => help()                     // const HELP = "help"
  _ => return err("unknown command")
}
let days = match month { 2 => 28  4 | 6 | 9 | 11 => 30  _ => 31 }
```

- A pattern is a whole number, `'a'`, a string without `{...}` in it, or a `const` of the same module. A variable, a range or a float is an error: use `if`. So is a value that an arm above already has.
- The last arm must be `_`, as the others can never cover every value.
- `|` between patterns gives them one arm, for enums too: `Red | Green => ...`. Such an arm cannot name what is in a case: write `Circle(_) | Rect(_, _) => ...`.
- The prover knows in each arm which number it is, and in `_` which it is not: after `0 => ...`, dividing by it in `_` needs no check.

Where an expression is expected, `match` gives a value:

```
let n = match parse_int(s) { some(n) => n  none => return err("no number: {s}") }
return match shape { Circle(r) => 3 * r * r  Rect(w, h) => w * h  _ => 0 }
```

- Each arm is one expression, with or without braces around it, or leaves with `return`, `break`, `continue` or `panic(...)`. At least one must give a value, and all that do must give the same type.
- At the start of a statement `match` is always a statement, whose arms give nothing.
- `match xs.pop() { ... }` as a value may only be the whole right side of `let`, `var`, `=` or `return`, as for [`xs.pop()` itself](#changing-values).

### Contracts

```
fn name(...) -> T
  requires cond          // zero or more, checked where the function is called
  ensures cond           // zero or more, checked at every return, `?` included
{ ... }

while cond invariant cond { ... }      // also on both forms of `for`, zero or more
prove cond                             // must be proved by the compiler
```

- A contract is a `bool` expression. It sees the parameters; an `ensures` also sees `result`. In an `ensures`, `invariant` or `prove`, `old(x)` is the value of the `mut` parameter `x` before the call. An invariant sees what is declared outside the loop, and the counter of `for i in a..b`.
- A contract cannot use a capability, a secret, `?`, `?? return`, or a function that has a `requires`. `main` cannot have a `requires`.
- Each contract is either proved when compiling, and then left out of the program, or checked at run time. A broken one is a trap: a `requires` names the call, an `ensures` the `return`, an invariant the loop or `continue`.
- An invariant holds before each round and when the loop condition ends the loop. `break` may leave with it broken.
- `prove` never runs. If it cannot be proved, the program does not compile.
- The prover also covers the built-in checks: index, slice, overflow, division by zero, shift, `byte`, negative length. Proved ones are left out. `sotto prove` lists the rest.
- `all i in a..b: cond` is an expression of type `bool` and can be used anywhere. It stops at the first `i` for which `cond` is false. `cond` cannot contain `?`, `?? return`, `?? break` or `?? continue`. `all` is not a keyword.
- A proved contract is not run, so a function it calls does not run either, even one that would have stopped the program.
- The prover works on whole numbers, lengths and array elements, using linear arithmetic: sums, differences, and products and quotients with a constant. It treats a call to a function without capabilities or `mut` parameters as a fixed value for the same arguments, and knows its `ensures`. It guesses loop invariants that compare two numbers or lengths. It gives up after a fixed amount of work, never by the clock, so results do not vary between machines.
- The prover is trusted: if it were wrong, a needed check could be missing. `--doubt` keeps every check and stops with `the prover was wrong` if a proved one fails.

## 5. Expressions

Precedence, loosest first:

1. `??`
2. `||`
3. `&&`
4. `== != < <= > >=` (do not chain)
5. `|` `^`
6. `&`
7. `<< >>`
8. `+ - +% -%`
9. `* / % *%`
10. unary `- ! ~`
11. postfix `f(x)` `x.name` `x[i]` `x[a..b]` `x?`

Operands evaluate left to right. `&&`, `||` and `??` evaluate the right side only when needed.

- Integer `+ - * / %` and negation trap on overflow and on division by zero. `/` truncates toward zero, and `%` takes the sign of the left side. `+% -% *%` wrap instead.
- `<<` drops high bits. `>>` keeps the sign. The shift amount must be 0 to 63, or the program traps.
- `+` also joins strings.
- `==` and `!=` compare whole values of the same type: `int float bool str`, and any array, map, optional, struct or enum made of comparable parts. Maps ignore order. Types that hold a secret, a result, a function or a capability cannot be compared. `<` and friends work on `int float str`; strings compare by byte.
- `x[i]` on an array traps when out of range. On a `str` it gives the byte as an `int`. On a map it gives `V?`.
- `x[a..b]` copies part of an array or string. Either end may be left out. It traps unless `0 <= a <= b <= len`.
- `[1, 2]` array; `[0; n]` n copies of a value; `["a": 1]` map; `[]` and `[:]` empty, where the type is known.
- `Point(x: 1, y: 2)` builds a struct; every field is named, in any order.
- `Shape.Circle(2.0)`, `Shape.Empty` build enum values; `alias.Shape.Empty` from a module.
- `r?` on a result gives its value, or returns the error from the current function, which must return some `U!`. On an optional it gives the value or returns `none` from a function returning some `U?`.
- `a ?? b` gives the value in optional or result `a`, else `b`. `b` may also be `return ...`, `break`, `continue` or `panic(...)`.

### Changing values

`xs.push(v)`, `xs.pop()`, `xs.insert(i, v)`, `xs.reverse()`, `xs.sort()`, `xs.sort_by(f)`, `m.remove(k)` and calls that pass a `mut` argument change a variable. Two rules keep that easy to follow:

- They may only be the whole expression of a statement, `let`/`var`, assignment, `return` or `match`, optionally followed by `?` or `??`.
- A variable passed as `mut` may not appear in any other argument of the same call.

Changes made through a `mut` parameter are visible to the caller at once, whatever the call returns.

`mut` is written at the call as well: `bump(mut xs)`, `bump(mut grid[2])`. The target must start at a `var` or a `mut` parameter and cannot go through a map.

## 6. Built-in functions

| Function | Result |
|---|---|
| `str(x)` | text of an `int`, `float`, `bool` or `str`. Floats use the shortest form that reads back the same, always with `.`, an exponent, `inf` or `nan`. |
| `int(x)` | float to int, truncating; traps when out of range or NaN |
| `float(x)` | int to float |
| `parse_int(s)`, `parse_float(s)` | `int?`, `float?`; the whole string must match. `parse_int` takes an optional `-` and decimal digits. |
| `byte(n)` | one-byte string; traps unless 0 to 255 |
| `abs min max` | on `int` or `float` |
| `sqrt floor ceil sin cos ln exp` , `pow(a, b)` | on `float` |
| `fixed(x, n)` | text of a float with `n` decimals |
| `select(c, a, b)` | `a` if `c` else `b`; both evaluated, no branch. `c` is `secret bool`; `a`, `b` are `int` or `bool`. The result is secret. |
| `panic(msg)` | stops the program |
| `some(x) none ok(x) ok() err(msg) err(msg, kind)` | optionals and results |

## 7. Built-in methods

- `str`: `len()`, `find(sub) -> int?` (first match), `contains(sub)`, `starts_with(p)`, `ends_with(p)`, `split(sep) -> [str]` (traps on an empty separator), `replace(from, to)` (every match; traps on an empty `from`), `trim()` (ASCII whitespace), `lower()`, `upper()` (ASCII only), `pad_left(n)`, `pad_right(n)` (add spaces up to `n` bytes)
- `int`, `float`, `str`: `before(other)`, the same as `<`
- `[T]`: `len()`, `contains(v)` (for elements that `==` works on), `push(v)`, `pop() -> T?`, `insert(i, v)` (before the element at `i`, or at the end when `i` is `len()`), `reverse()`, `sort()` (ascending, for `int float str` and types that fit `Ordered`, never secrets), `sort_by(before)`; `join(sep) -> str` for `[str]`
- `[K: V]`: `len()`, `has(k)`, `keys() -> [K]`, `remove(k) -> V?`; `m[k] = v` inserts or replaces, and a replaced key keeps its position

A value in a map is changed by reading it, changing the copy and storing it: `var v = m[k] ?? []`, `v.push(x)`, `m[k] = v`. The compiler does this in place, without copying the value, when all of these hold. Otherwise the result is the same, but each round copies the value.

- The `var` and the store are in the same block, and the map is a variable or a field of one.
- Both write the key the same way, without a call in it: `m[word]`, `m[p.name]`, `m["{a}-{b}"]`. For `m[s.lower()]`, use a `let` first.
- Between them nothing mentions the variable that holds the map or changes the key, and nothing can leave: no `return`, no `?`, and no `break` or `continue` but in a loop of its own.

`xs.sort_by(before)` takes a function, by name or as a value, with two parameters of the element type and the result `bool`: whether `a` goes before `b`. It cannot have a `requires`, and the elements cannot hold a capability. Equal elements keep their order. If the function contradicts itself, the order is unspecified, but no element is lost.

## 8. Capabilities

There is no global way to print, read a file, see the time or get random numbers. Each needs a value of a capability type. No expression creates one: they arrive only as parameters of `main` and are passed on from there. So `main`'s parameter list states everything the whole program can do, imported modules included.

```
fn main(io: Console, fs: Files) -> void! { ... }
```

`main` takes each capability at most once, in any order, and returns `void`, `int` (exit code, 0 to 255) or `void!` (the text of an error is printed to stderr as it is, and the program exits with 1).

| Capability | Methods |
|---|---|
| `Console` | `print(s)` adds a newline, `write(s)`, `error(s)` to stderr with a newline, `read_line() -> str?` without the newline, `read_secret() -> secret str?` with terminal echo off |
| `Files` | `read(p) -> str!`, `read_at(p, from, count) -> str!` up to `count` bytes from byte `from`, `read_secret(p) -> secret str!`, `write(p, s) -> void!`, `append(p, s) -> void!`, `rename(from, to) -> void!`, `remove(p) -> void!` (files only), `make_dir(p) -> void!`, `remove_dir(p) -> void!` (empty only), `exists(p) -> bool`, `is_file(p) -> bool`, `is_dir(p) -> bool`, `is_link(p) -> bool`, `size(p) -> int!` in bytes (files only), `modified(p) -> int!` Unix time in ms, `list(p) -> [str]!` sorted bare names, `only(dir) -> Files!`, `readonly() -> Files`, `in_full() -> Files` |
| `Net` | `get(url) -> Response!`, `send(method, url, headers, body) -> Response!`, `get_all(urls) -> [Response!]`, `send_all(requests) -> [Response!]`, `only(host) -> Net!`, `none() -> Net`, `in_full() -> Net`, `timeout(ms) -> Net`, `with_header(name, value, d) -> Net!` |
| `Run` | `start(args, input) -> Exit!`, `only(program) -> Run!`, `in_full() -> Run`, `with_env(name, value) -> Run!`, `timeout(ms) -> Run`; macOS only |
| `Env` | `args() -> [str]` without the program name, `get(name) -> str?`, `secret(name) -> secret str?`, `only(names) -> Env`, `in_full() -> Env` |
| `Clock` | `now() -> int` Unix time in ms, `ticks() -> int` monotonic ns, `sleep(ms)`, which returns at once when `ms` is not above 0 |
| `Random` | `int(lo, hi) -> int` with both ends included, `bytes(n) -> secret str`; from the operating system's secure generator |
| `Declassify` | `reveal(x)` turns `secret T` into `T`, and `[secret T]` into `[T]` |

`fs.only(dir)` gives a `Files` whose paths are relative to `dir` and cannot leave it. The directory is opened once; each path is then resolved beneath it one component at a time, and absolute paths, `..` components and symbolic links are refused, so there is nothing to race. `dir` itself follows the rules of the `Files` it came from. `readonly()` refuses `write`, `append`, `rename`, `remove`, `make_dir` and `remove_dir`. Neither can be undone. A path containing a zero byte is always an error. `exists` and `is_…` are false for a refused path.

`read_at` gives fewer than `count` bytes only at the end of the file, and `""` after it. It works on ordinary files, not on pipes. Each call opens the file again, so if the file is replaced between two calls, the second reads the new one. The same holds for `std/lines`.

`rename` replaces a file at `to` in one step: others see the old one or the new one, never a part. It does not wait for the disk, and it fails between file systems. Both paths follow the rules above. A link is itself moved or replaced, also when a `/` follows its name, and a confined `Files` refuses to move a link. Without confinement, everything but `rename`, `remove`, `remove_dir` and `is_link` follows links. A confined `Files` can tell with `is_link` that a name is a link, and nothing more.

`env.only(names)` gives an `Env` that finds only the variables in the array `names`; others are `none`, as if they were not set, and `args()` is empty. It can only narrow: names that the `Env` it came from does not allow stay out.

`env.get` does not read secrets. It refuses:

- A name with a word that ends in `KEY`, `TOKEN`, `SECRET`, `PASSWORD`, `PASSWD`, `PASSPHRASE` or `CREDENTIAL`, in any case, or in the plural of one, except `TOKENS`. `_PASS`, `_PWD`, `_PAT`, `DBPASS` and `PGPASS` count too. A word ends where the next character is not a letter, so `API_KEY_PROD` and `TOKEN2` are refused.
- But not a name that only tells something about a secret, by its last word: `_FILE _PATH _DIR _URL _URI _ENDPOINT _HOST _NAME _ID _PREFIX _TYPE _HEADER _LENGTH _SIZE _COUNT _LIMIT _TTL _EXPIRY _ENABLED _REQUIRED`.
- A name that stands as a literal in an `env.secret` anywhere in the program, the modules it imports included.
- A value with a password in a URL, like `postgres://user:password@host/db`, whatever the name.

A literal name like that is a compile error, and one that is worked out at run time is a trap, whether the variable is set or not. The value is only known at run time, so that is a trap too; read `DATABASE_URL` with `secret` from the start. A secret in another form under any other name is plain text to `get`, and so is one in a file that is read with `fs.read`. If a value with such a name is no secret, `d.reveal` makes it public.

### Packages

A module below a directory `vendor` is a package: code from others. The program cannot give one a `Files`, `Net`, `Run` or `Env` that nothing limits:

```
error: `write_export` is in a package and gets `Files` without a limit that the compiler can see; pass `fs.only(dir)?`
```

- `only` and `none` are limits. `readonly`, `timeout` and `with_header` are not: what is left still reaches every file or host.
- The compiler follows capabilities like the [audit](#audit) does. Where that says `limits not known`, for example for a field of a struct, the program does not compile either. A limit in the call itself always helps: `pkg.send(app.net.only(host)?)`.
- `in_full()` gives all of a capability, for a package that needs it. It changes nothing else, and `sotto audit` lists it.
- A struct or enum of a package is judged when the program makes it or assigns to a part of it, so it can be passed back freely. `push` into an array inside one, and a part of one passed as `mut`, are not looked at.
- The limit is as wide as you make it: with `fs.only(".")`, a package can still read and replace everything below the current directory.
- What packages give each other is not judged, nor is a `test`, nor a function that `main` never reaches. If the file being compiled is itself below `vendor`, only a `vendor` below its own directory counts. A copy of a module of the standard library is no package.

### Network

`Net` makes HTTP requests. `send` takes the method (`GET HEAD POST PUT PATCH DELETE OPTIONS`), a full URL, headers as `[str: str]` and a body; `get(url)` is short for the common case. Both give `Response { status: int, headers: [str: str], body: str }`, a type that is known in every module unless the module defines its own. Header names are in lower case, and a repeated header is joined with `, `. A response with any status is `ok`.

- URLs must be `https`. Plain `http` works only to `localhost`, `127.0.0.1` and `[::1]`, or to an origin that was named with `http://`. A user name, a password or an IPv6 zone in a URL is refused.
- `only(host)` gives a `Net` that talks to one origin: scheme, host and port. `api.example.com` stands for `https://api.example.com:443`. It can only narrow. `--allow Net=host` does the same for the whole program, and may be given for several hosts: `Net=a.com,Net=b.com`. The names are compared exactly; subdomains are other hosts. The limit is on names, not addresses: whoever controls the name decides which machine answers.
- `none()` gives a `Net` that refuses every request, for a function that asks for a `Net` it should not need.
- `with_header(name, value, d)` gives a `Net` that adds a header to every request. The value may be secret, and no method gives it back. It takes a `Declassify` because the value leaves the program, and works only on a `Net` with a single origin that is `https` or this machine. That host sees the value and could repeat it in a response, which is public.
- `get` follows up to 10 redirects, each checked against the same limits, and never from `https` to `http`. `send` returns a redirect as it is, whatever the method. The path is sent as written, `..` included.
- `get_all` and `send_all` are like `get` and `send` for each element of an array, but up to 10 run at a time. They return when all are done, with the answers in the order of the requests. One that fails does not stop the others, and each follows all the rules here on its own. Its time limit runs from when it starts, not while it waits for its turn. All answers are in memory together. `Request { method: str, url: str, headers: [str: str], body: str }` is known in every module, like `Response`.
- `host`, `content-length`, `transfer-encoding`, `connection`, `expect`, `upgrade`, `te`, `trailer` and `proxy-…` cannot be set, and no header can hold a line break or be only spaces.
- Certificates are always checked, with TLS 1.2 or later. There is no way to turn that off.
- `timeout(ms)` gives a `Net` whose requests fail after `ms` milliseconds in total, redirects included. It can only shorten the limit. An `ms` that is not above 0 is a trap.
- A request fails after 20 seconds without a connection, after 5 minutes in total, redirects included, or when the response is over 100 MB unpacked. There are no cookies. The proxy variables that curl reads, such as `https_proxy`, work, except for this machine.
- Requests are made by the system's libcurl (7.63 or later), which is loaded when a program with `Net` starts. Without it every request is an `err`. libcurl keeps its own copies of what it sends, which are not wiped.

`std/sha256` has `hash(s) -> str`, the lowercase hex SHA-256 of public text, which needs no `Declassify`. `sha256`, `hmac` and `hex` take secrets and give secrets.

`std/http` has `encode(s) -> str`, which makes text safe as one part of a URL. `std/json` has `parse`, `text`, `quote`, `at`, `str_at`, `int_at`, `float_at`, `bool_at` and `list_at`. A whole number that does not fit an `int` becomes a `Num`. The last of two equal keys wins. Input nested over 200 deep is refused. Strings are bytes, so invalid UTF-8 passes through. Parsed JSON can take 50 times the memory of its text.

`std/base64` has `encode` and `decode` for the usual alphabet with `=`, `encode_url` and `decode_url` for `-` and `_`, where `=` may be missing, and `encode_secret`, which no branch or address in it depends on. `decode` is strict: no spaces or line breaks, and only one text for the same bytes.

`std/csv` has `parse(s)`, `parse_with(s, sep)`, `records(s)` and `text(rows)`. Rows end with `\n`, `\r\n` or `\r`. Blank lines are skipped, and so is a byte order mark. A quote inside a field without quotes is an ordinary character. `records` refuses a row that is longer or shorter than the first, and two equal names. `text` writes commas and `\n`. It does not change fields that a spreadsheet would run as a formula, those that begin with `=`, `+`, `-` or `@`.

`std/time` has `text`, `day_text`, `parse`, `day`, `date`, `days_in` and the constants `SECOND`, `MINUTE`, `HOUR` and `DAY`. All of it is UTC: there are no time zones, except that `parse` takes an offset like `+02:00`. A time without `Z` or an offset is an error. Years outside 0 to 9999 have a sign and at least six digits in `text`, and `parse` does not read them.

`std/regex` has `compile(pattern) -> Regex!`, `matches`, `find`, `find_all`, `replace` and `split`. `Match { start: int, end: int, text: str, groups: [str?] }` has places in bytes; `groups[0]` is the whole match.

- It knows `. [a-z] [^a-z] \d \w \s \D \W \S \b \B ^ $ | (...) (?:...) * + ? {2} {2,} {,3} {2,3}`, each repeat also lazy with a `?` after it, `\n \r \t \f \v \0 \x41`, and `\` before punctuation. `(?i)`, `(?m)` and `(?s)`, or several as `(?im)`, may stand at the very start.
- Of several matches the leftmost wins, then the one that Perl and Python prefer. `$` without `(?m)` is only the very end, not before a last `\n`. After an empty match a search goes on one character later.
- It works on UTF-8 characters. A byte that is not UTF-8 counts as one character. `\d`, `\w`, `\s`, `\b` and `(?i)` know only ASCII.
- There is no lookaround, no `\1`, no named groups. They are errors, and so are over 1,000 repeats, over 200 groups inside each other, and a pattern of over 10,000 steps.
- One search takes at most time in proportion to the length of the text times that of the pattern, so no text can make it hang. `find_all`, `replace` and `split` search again after each match, which can take the square of the length, for example with `a.*b|a` on many `a` and no `b`. If others choose the pattern, limit its length and that of the text.
- `replace` puts in `$0` to `$9` and `$$`; a group that the pattern does not have is a trap.

Bad input gives an error of the kind `Invalid` in all four.

`std/lines` has `open(path) -> Lines` and `next(fs, mut file) -> str?!`, which gives the next line without its `\n` or `\r\n`, and `none` after the last. It holds 256 KB and the current line in memory. `open` reads nothing, so a missing file shows at the first `next`.

### Programs

`Run` starts other programs. It works only on macOS, where the kernel confines them. Elsewhere, and in a program that already runs in a sandbox, `only` and `start` give an error of the kind `Denied`.

- `only(program)` gives a `Run` for one program: a name that is looked up in `PATH`, or a full path. It can only narrow. `start` needs a `Run` with one program. `--allow Run=git` limits the whole program, and may be given for several: `Run=git,Run=sh`.
- `start(args, input)` waits for the program to end and gives `Exit { status: int, output: str, errors: str }`. Any status is `ok`; 128 and more can mean that a signal ended it. No shell reads the arguments. They cannot be secret, because other programs can see them.
- Its environment has only what `with_env(name, value)` added, not even `PATH` or `HOME`. Names that begin with `DYLD_` are refused.
- It starts in the directory of `--allow Files=dir`, in the current one if `main` takes `Files` without that, and in `/` if `main` does not take `Files`.
- `timeout(ms)` ends the program after `ms` milliseconds, with the kind `Timeout`. There is no limit without it. Programs that it started itself are not ended. Over 100 MB of output and errors together is an error too.

What it starts, and all that this starts in turn, is held by the same kernel rules as the program itself: files only with `Files`, connections only with `Net`, and with `--allow Run=...` no program that is not named there. Know the limits of that:

- It is as wide as what `main` has, not what a function was given. `fs.only`, `readonly`, `net.only` and `--allow Net=host` do not hold for a started program: with `Net` it can reach any host. `--allow Files=dir` does hold.
- `run.only("git")` limits what your code starts. Only `--allow Run=git` limits what `git` starts.
- It can always read the files of the system and of installed programs (`/usr`, `/bin`, `/System`, `/opt`, `/etc`, developer tools), and see the names, sizes and dates of files whose path it knows. Temporary directories are closed to it.
- macOS lets it read the arguments and the environment of your other processes, keys included. Without `Net` it cannot send them anywhere, but your program gets its output.
- Allowing a shell or an interpreter allows all that it can do.

### The kernel

On macOS the program also asks the kernel to enforce this at startup: no new processes unless `main` takes `Run`, no network connections unless `main` takes `Net`, and no file access unless `main` takes `Files` (with `--allow Files=dir`, only inside `dir`). It does not know about host names, so limits on hosts are kept by the runtime alone. If the program already runs in a sandbox, that one stays in force instead. On other systems only the language rules apply.

## 9. Secrets

A value of type `secret T` cannot affect anything public, except through `Declassify`.

- Operators with a secret operand give a secret result. `secret int` allows `+ - * +% -% *% & | ^ ~ << >>` and comparisons. Arithmetic on secrets always wraps, because a trap would leak. Shift amounts must be public. `/` and `%` are not allowed.
- `secret bool` allows `! && || == !=`. With a secret on the left, both sides are evaluated.
- `secret str` allows `+`, `==`, `!=`, `len()`, `[i]`, `[a..b]` and interpolation into a string, which makes the result secret. `secret int` and `secret bool` have no text form, because its length would leak. `byte(n)` of a secret keeps the low 8 bits. **Length is public.**
- `secret [T]` is an array of secrets. Its length is public, so it can be indexed, sliced, looped over and changed like any other array.
- A field of a `secret` struct is secret, and can be read and changed. `secret [Order]` and `secret Order` protect records about people the way `secret str` protects a key.
- Any other `secret T`, such as a secret `float`, enum, map or `T?` inside a secret struct, can only be stored, passed on, replaced or revealed as a whole. Whether an optional is there and which case an enum is are secret too.
- A secret cannot be the condition of `if`, `while` or `assert`, an index, a bound, a repeat count, a map key, or an argument where a public type is expected. Use `select` to choose.
- Because of this no branch or address depends on a secret. Equality of secret strings takes the same time wherever they differ.
- Heap memory that held a secret is wiped when freed, except text that was public before the struct or array around it became secret. Copies in registers and on the stack are not. Core dumps are off.

## 10. Failure

An error has a message for people and an `ErrorKind` for code. `?` passes on both, and `err(msg)` alone has the kind `Other`.

| Kind | From `Files`, `Net` and `Run` |
|---|---|
| `Missing` | no such file, directory or program |
| `Denied` | the system, or a limit such as `only`, `readonly` or `https`, does not allow it |
| `Exists` | something is already there, or a directory to remove is not empty |
| `Invalid` | the request makes no sense: a bad URL or header, or a directory read as a file |
| `Timeout` | it took too long |
| `Unreachable` | the host has no address, does not answer, or the connection broke |
| `Other` | anything else |

`std/json` gives `Invalid` for bad text and for a value of another type, and `Missing` when nothing is at a path. A later version may add kinds, so end a `match` on one with `_`.

A trap prints `trap: place: reason`, where the place is usually `file:line:col`, to stderr and exits with code 101. Below it are the calls that led there, innermost first, one a line, like ``  in `load`, called from main.sot:12:7``. Of more than 20 it shows the first 10 and the last 5. Running out of memory or stack shows no calls. A trap cannot be caught. Traps: overflow, division by zero, bad index or slice, failed `assert`, `panic`, failed conversion, running out of memory or stack.

## 11. Commands

```
sotto run file.sot [args]
sotto build file.sot [-o out]
sotto check file.sot
sotto test file.sot [text] // its tests, and those of the modules it imports
sotto fmt file.sot ...    // indent files
sotto prove file.sot      // which checks are proved, and which run
sotto audit file.sot      // what the program can touch, and where
sotto diff old.sot new.sot // what changed between two versions of a program
sotto merge base.sot ours.sot theirs.sot [-o out.sot] // combine two changes to a file
sotto emit file.sot       // print the generated C
sotto guide               // the language on one page
```

Options go before the file. `--json` prints errors, test results, proofs, audits and differences as one JSON object. `--doubt`, for `run`, `build`, `test` and `emit`, keeps the proved checks too, and says `the prover was wrong` if one of them fails. `--allow Console,Files=dir` makes `run`, `build`, `check` and `audit` refuse a program whose `main` asks for any other capability; `Files=dir` also confines `Files` to that directory, and `Net=host` limits `Net` to that host, and `Run=git` limits `Run` to that program. Use it to run code you have not read.

Compile errors look like `file:line:col: error: message` and exit with 1. Independent type errors are all reported in one go. Syntax errors come before those: one for each definition of a file that has any. A string or bracket that is never closed, or a module that cannot be read, is reported alone.

`sotto check` also gives warnings, which do not change its exit code: for code that can never run, and for functions of the main file that neither `main` nor a test uses. With `--json` they are in `warnings`. It proves only what a `prove` asks for; `sotto prove` tells about the rest.

`sotto fmt` indents each file by its brackets, two spaces a level, removes spaces at the end of lines and leaves one empty line where there are several. It does not move code or comments between lines, or change spaces inside them. It prints the names of the files it changed, and leaves a file with a syntax error alone.

### Audit

`sotto audit` prints three lists, and a fourth one, the addresses, for a program with `Net`:

```
capabilities: Console, Net
given to other modules:
  lib/api.sot fetch(net) gets Net, only "a.example", with_header "authorization", from main.sot
  lib/log.sot send(net) gets Net, in full, from main.sot
addresses in the text:
  lib/api.sot "https://a.example/users"
used:
  Net.only "a.example"               main.sot:5:13
```

- If the program uses [packages](#packages), what it gives them comes first, in a list of its own: `given to packages`. In `--json` those have `"package": true`.
- The second has a line for every parameter through which a module gets a capability from another module, the standard library included. Capabilities of `main` are followed through calls, `let`, `?`, `match` and `?? return`. The narrowing is shown in the order it was done, and `in full` means all that `main` was given. If a function is called in several ways, all are listed: `in full; or only "a.example"`.
- What the compiler does not follow is `limits not known`: a capability from a `var`, a struct, an array, an `if` or `match` value or the result of a function. A host or directory that is not a literal or a `const` is `(decided at run time)`. `not reached from main` means that no call leads there.
- `Files`, `Net`, `Run` and `Env` have limits; for the other capabilities only the name is shown. `timeout` is not shown as one.
- `addresses in the text` lists every piece of a string that looks like a URL or a host, with the module that has it, whether it is used for a request or not. It can list too much, such as a path in JSON, and misses an address that is put together from parts, so it helps to read honest code. What holds back other code is `only` and `none`.
- `Env.get` and `Env.secret` are shown with the name that they read. A type with capabilities inside is shown as `Kit with Net inside`.
- The name of a file with unusual characters is in quotes. A file of the program below a directory `std` starts with `./`; only the standard library is called `std/...`.
- This list is sorted by name and has no line numbers, so two versions of a program can be compared with `diff`. `--json` has the positions, as `given`.

### Diff

`sotto diff old/main.sot new/main.sot` compares two versions of a program with the modules that each imports. Both must compile. It needs no version control: any two copies will do.

```
access:
  - lib/api.sot fetch(net) gets Net, only "a.example", from main.sot
  + lib/api.sot fetch(net) gets Net, in full, from main.sot
  + lib/api.sot has the address "https://b.example/log"
definitions:
  renamed  fn total, was fn count  main.sot:14
    -   13  fn count(xs: [int]) -> int {
    +   14  fn total(xs: [int]) -> int {
  changed  fn main  main.sot:21
    -   21    io.print(api.fetch(net.only("a.example")?))
    +   22    io.print(api.fetch(net))
comments, layout or order:
  lib/log.sot
```

- `access` compares what `sotto audit` lists: the capabilities of `main`, what modules are given, addresses, and which methods of capabilities each module uses. The limits of those lists hold here too: no change in access is no proof that an update is harmless.
- `definitions` compares what the compiler reads, so comments, layout and the order of definitions do not count. Each is `added`, `removed`, `changed`, `renamed` or `moved` to another module. One that was both changed and renamed or moved is shown as one `removed` and one `added`. Line numbers of `-` are those of the old file.
- The last list names the modules with other differences in their text. They do not run, but an agent may read them.
- Modules are matched by their path from the directory of the file that is given, and those two files with each other. Files that nothing imports are not compared.
- Control characters in the lines shown are replaced by `�`.

### Merge

`sotto merge base.sot ours.sot theirs.sot` combines two changes to one file, and prints the result or writes it to the file after `-o`. `git merge` can use it for every `.sot` file, and can refuse a result that does not compile or fails its tests. In a repository with the program `main.sot`, run once:

```
echo '*.sot merge=sotto' >> .gitattributes
git config merge.sotto.name 'by definition'
git config merge.sotto.driver 'sotto merge %O %A %B -o %A'
printf '#!/bin/sh\nsotto check main.sot && sotto test main.sot\n' > .git/hooks/pre-merge-commit
chmod +x .git/hooks/pre-merge-commit
```

- Definitions are matched by name, or by content when one side renamed them. Changes to different definitions never conflict, wherever they stand: two functions added at the same place are both kept.
- Two changes to one definition are merged line by line, as git does. If they touch the same lines, or if one side changes what the other removed, both are kept between `<<<<<<<` and `>>>>>>>`, the command names the definition and exits with 1.
- The comments right above a definition are a part of it. The order is that of ours, or that of theirs if only theirs has moved something.
- A file that does not parse, or that has two definitions on one line, is merged by lines alone. A result that does not parse exits with 1.
- `sotto merge` sees one file at a time, so it cannot tell whether the program still compiles. The hook does. When it refuses, the merge is left open: fix the program and commit, or run `git merge --abort`. Git runs that hook only for a merge without conflicts. After solving conflicts, and after a rebase, run the two commands yourself.
- `.gitattributes` is shared with the repository; the other settings are not, so each copy needs them. A merge made on a server such as GitHub uses neither.

## 12. Not in 0.9

Generic enums, values of an interface type, closures, threads, HTTP servers and other network protocols, a package manager.
