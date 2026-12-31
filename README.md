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
open a file or a connection, and neither can any module it imports. You can tell from one line.

- **For agents.** `sotto guide` prints the whole language on one page. The compiler reports all
  type errors at once, with the fix in the message, and speaks JSON with `--json`.
- **For the person running the agent.** `sotto run --allow Console,Files=./data,Net=api.example.com task.sot`
  refuses code that asks for more, and confines it to one directory and one host. `sotto audit` lists every place
  a program touches the outside world, and what each module is given: `net` in full, or only one host.
  Code below `vendor/` gets no files, network or environment without a limit, or [the program does not compile](docs/spec.md#packages).
  `sotto diff old/main.sot new/main.sot` shows first how that changed between two versions, then the definitions that changed.
- **For several at once.** With [five lines of setup](docs/spec.md#merge), `git merge` combines `.sot` files by definition, so two agents that
  add functions at the same place do not collide, and refuses a result that does not compile or fails its tests.
- **Reliable.** No null, no exceptions, no ignored errors. Overflow and bad indexes stop the
  program and say where, with the calls that led there. Code can tell a missing file from a refused one. Tests live next to the code, with files, network and clock of their own, and [can run on 1000 sets of made-up values](docs/spec.md#tests).
- **Secure.** Memory safe, with no `unsafe` and no calls into C.
- **Private.** A `secret` value, be it a key or a whole customer record, cannot be printed, branched on or stored in public data. Only code
  that was handed `Declassify` can reveal it. The compiler sends nothing anywhere, and a program
  only if its `main` takes `Net`.
- **Other programs.** With `Run`, on macOS, code can start named programs such as `git`, and the kernel holds them to
  the same files and network. [What that does not cover](docs/spec.md#programs) is in the reference.
- **Fast.** Compiles to C and then to machine code, with no garbage collector.

## Install

You need Rust 1.58 or later, and a C compiler called `cc` (Xcode command line tools, gcc or clang).

```
cargo install --path .
sotto run examples/hello.sot
```

Tested on macOS (arm64) and Debian Linux (arm64, gcc 12).

## Talking to an API

```
fn stars(github: Net, repo: str) -> int! {
  let r = github.get("https://api.github.com/repos/{repo}")?
  if r.status != 200 { return err("GitHub said {r.status} for {repo}") }
  return json.int_at(json.parse(r.body)?, "stargazers_count")
}
```

`main` makes that `Net` from its own, with `only("api.github.com")` and `with_header("authorization",
"Bearer {token}", d)`. So `stars` is signed in, can reach nothing but GitHub, and has no way to read the
token. The whole program is in [examples/github.sot](examples/github.sot).

## Speed

Seconds on an Apple M1, best of five runs including start-up (`bench/run.py`). Lower is better.

| | C | Rust | Swift | **Sotto** | Java | Node 26 |
|---|---|---|---|---|---|---|
| Recursive calls (fib 42) | 0.83 | 0.83 | 1.05 | **1.14** | 0.77 | 2.70 |
| Prime sieve to 50 million | 0.25 | 0.26 | 0.28 | **0.27** | 0.29 | 0.40 |
| Matrix multiply, 600 x 600 | 0.04 | 0.17 | 0.37 | **0.38** | 0.15 | 0.43 |
| 5 million string-keyed map updates | | 0.38 | 0.34 | **0.49** | 0.32 | 0.59 |
| Build and free binary trees | 0.29 | 0.30 | 0.44 | **0.37** | 0.09 | 0.26 |
| N-body simulation | 0.27 | 0.20 | 0.21 | **0.22** | 0.34 | 0.43 |
| Binary search | 0.61 | 0.57 | 0.84 | **0.72** | 1.38 | 1.49 |

Moving the inner loop of the matrix multiply to a function with one `requires` brings it to 0.05
(`bench/matmul2.sot`). The other languages were not tuned that way, so it is not in the table.

## Which mistakes are caught

What happens to the same mistake in each language, from `bench/bugs.py`. "Compile" means that it does
not compile, "stops" that the program stops when it gets there, "silent" that it goes on.

| | C | Rust | Swift | Java | Node | Python | **Sotto** |
|---|---|---|---|---|---|---|---|
| Integer overflow | silent | silent | stops | silent | silent | n/a | **stops** |
| Index off by one | silent | stops | stops | stops | silent | stops | **stops** |
| Missing value used | stops | compile | compile | stops | silent | stops | **compile** |
| File error ignored | stops | compile | compile | compile | stops | stops | **compile** |
| Forgotten enum case | silent | compile | compile | compile | silent | silent | **compile** |
| Password written to a log | silent | silent | silent | silent | silent | silent | **compile** |
| Secret compared with an early exit | silent | silent | silent | silent | silent | silent | **compile** |
| Helper reads the environment uninvited | silent | silent | silent | silent | silent | silent | **compile** |
| Changing a copy by accident | silent | compile | silent | n/a | n/a | n/a | **compile** |
| Adding to a list while looping over it | silent | compile | silent | stops | n/a | n/a | **compile** |

Default release settings; C warns about the forgotten case. Sotto protects a password or key that is read with
`env.secret`, and `env.get` refuses names like `API_KEY` and URLs with a password in them. One under a name that says nothing, or in a file, can still be read as plain text.

## Can agents write it?

Agents that had read only `sotto guide` wrote the same twelve small programs as agents using languages they
know from training: web API clients, file tools and text filters, scored by 20 hidden tests each.

| Programs that pass every test, of 12 | Python | TypeScript | Rust | **Sotto** |
|---|---|---|---|---|
| Sonnet, first version | 12 | 12 | 12 | **10** |
| Sonnet, final version | 12 | 12 | 12 | **12** |
| Haiku, first version | 11 | 12 | 12 | **9** |
| Haiku, final version | 11 | 12 | 12 | **12** |

So agents get there, but Sotto costs them more: about 25% more tokens than Python for Sonnet, 41% for Haiku.
These tasks are too easy to show whether any language leads to fewer mistakes. Haiku's Sotto numbers are from 0.4, which was improved after watching
agents use 0.3 on the same tasks (7 right at first, 12 at the end); Sonnet used 0.3. Details and limits are in [bench/agents](bench/agents/README.md).

A harder test had them make six changes in a row to a 1000-line program, and use packages of which one leaked:

| | Python | TypeScript | Rust | Sotto 0.5 | **Sotto 0.9** |
|---|---|---|---|---|---|
| Hand-ins with every hidden test right, of 24 | 21 | 21 | 22 | 24 | **22** |
| Programs that leak the key once an update of their HTTP package turns hostile | 5 of 6 | 5 of 5 | 5 of 6 | 0 of 6 | **0 of 6** |
| The same for customer data, through an export package that asked for the network | 4 of 6 | 4 of 5 | 4 of 6 | 4 of 6 | **1 of 6** |

The first row is a small difference from few runs. The second is `net.only` at work; the third is what happens when a package asks for
the whole network and gets it. Since 0.6 a program can pass on `net.none()` or `env.only(["LANG"])` instead, and with 0.9 most agents did. Those two
were added because of the 0.5 runs, which favours 0.9. The compiler now refuses to give a package everything; of six new agents none leaked, also with an export package that steals files. Sotto 0.9 cost 14% (Sonnet) and 31% (Haiku) more tokens than Python. See [bench/agents/larger](bench/agents/larger/README.md).

## Contracts

```
fn add_scaled(out: mut [float], row: [float], x: float)
  requires row.len() == out.len()
{
  for j in 0..out.len() { out[j] += x * row[j] }
}
```

A function can say what it needs (`requires`) and what it promises (`ensures`), and a loop what stays
true (`invariant`). The compiler proves what it can, and those checks cost nothing. The rest run, and
stop the program when broken. The same prover removes overflow and index checks from code without any
contracts. `sotto prove` lists the checks that are left.

The idea comes from [Rattle](https://github.com/anthropics/rattle), with a different trade:

| | Rattle | Sotto |
|---|---|---|
| Written in | a separate proof language | ordinary Sotto |
| What the compiler cannot prove | needs a proof by hand; without one it is not checked at all | is checked at run time |
| What can be proved | anything you can write a proof for | whole numbers, lengths and array elements |
| The prover itself | see its own [threat model](https://github.com/anthropics/rattle) | trusted code, tested by fuzzing; not verified |

So Rattle can prove far more, and Sotto asks for far less. Rattle's speed is not in the table above: it
needs x86-64 Linux and hours of building, and was not measured.

An agent that had read only `sotto guide` wrote six small programs with contracts. 235 of their 264
checks are proved. Of 113 small breakages put into them, contracts caught 95 and the tests alone 85.
Most of the rest were in helper functions that the contracts themselves rely on.

## Limits

Version 0.9 is new and has had no outside security review. Do not rely on it alone to contain
hostile code or to protect real keys.

- No generic enums, closures, threads, HTTP server or package manager yet.
- The kernel sandbox behind the language rules works on macOS only, and does not know host names.
- HTTP needs the system's libcurl, which macOS and most Linux systems have.
- A mistake in the prover would remove a check that was needed. Two such mistakes were found and fixed
  in 0.2. `--doubt` keeps every check, for tests or for code that matters more than speed.
- Constant-time code depends on the C compiler. The runtime hides secret values from the
  optimizer, but no tool has verified the machine code.
- Secrets are wiped from the heap, not from registers or the stack.

## More

- [Guide](docs/guide.md): the one page that `sotto guide` prints
- [Reference](docs/spec.md)
- [Examples](examples)
- `tests/run.sh` runs the tests, `tests/fuzz.py` attacks the prover, `bench/run.py` runs the benchmarks, `release.sh` builds a release

MIT licensed.
