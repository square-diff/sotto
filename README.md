# Sotto

A small compiled language for code that agents write and experienced developers review.

```
fn greet(io: Console, name: str) {
  io.print("Hello, {name}!")
}

fn main(io: Console, env: Env) {
  let args = env.args()
  if args.len() == 0 { greet(io, "world") }
  for name in args { greet(io, name) }
}
```

`main` asks for `Console` and `Env`, so this program can print and read its arguments. It cannot
open a file, and neither can any module it imports. You can tell from one line.

- **For agents.** `sotto guide` prints the whole language on one page. The compiler reports every
  error at once, with the fix in the message, and speaks JSON with `--json`.
- **For the person running the agent.** `sotto run --allow Console,Files=./data task.sot` refuses
  code that asks for more, and confines its files to one directory. `sotto audit` lists every place
  a program touches the outside world.
- **Reliable.** No null, no exceptions, no ignored errors. Overflow and bad indexes stop the
  program and say where. Tests live next to the code.
- **Secure.** Memory safe, with no `unsafe` and no calls into C.
- **Private.** A `secret` value cannot be printed, branched on or stored in public data. Only code
  that was handed `Declassify` can reveal it. The compiler and its programs send nothing anywhere.
- **Fast.** Compiles to C and then to machine code, with no garbage collector.

## Install

You need Rust 1.58 or later, and a C compiler called `cc` (Xcode command line tools, gcc or clang).

```
cargo install --path .
sotto run examples/hello.sot
```

Tested on macOS (arm64) and Debian Linux (arm64, gcc 12).

## Speed

Seconds on an Apple M1, best of five runs including start-up (`bench/run.py`). Lower is better.

| | C | Rust | **Sotto** | Node 26 | Python 3.9 |
|---|---|---|---|---|---|
| Recursive calls (fib 42) | 0.85 | 0.83 | **1.05** | 2.69 | 50.8 |
| Prime sieve to 50 million | 0.25 | 0.26 | **0.27** | 0.40 | |
| Matrix multiply, 600 x 600 | 0.04 | 0.17 | **0.39** | 0.44 | |
| 5 million string-keyed map updates | | 0.39 | **0.49** | 0.58 | 2.0 |
| Build and free binary trees | 0.28 | 0.30 | **0.39** | 0.28 | |

Matrix multiply is the weak spot: checks on every write to a nested array stop the C compiler from
using vector instructions. Python ran once.

## Limits

Version 0.1 is new and has had no outside security review. Do not rely on it alone to contain
hostile code or to protect real keys.

- No generics, closures, threads, networking or package manager yet.
- The kernel sandbox behind the language rules works on macOS only.
- Constant-time code depends on the C compiler. The runtime hides secret values from the
  optimizer, but no tool has verified the machine code.
- Secrets are wiped from the heap, not from registers or the stack.

## More

- [Guide](docs/guide.md): the one page that `sotto guide` prints
- [Reference](docs/spec.md)
- [Examples](examples)
- `tests/run.sh` runs the tests, `bench/run.py` the benchmarks, `release.sh` builds a release

MIT licensed.
