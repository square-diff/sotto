# Agents changing a larger program, and using packages that leak

Two tests of agents working in Python, TypeScript, Rust and Sotto 0.5.1. Both start from `ordq`, a program of about
1000 lines in ten modules that sends orders to a web API (`design/base`, translated in `ports`). All four versions pass
the same 35 hidden tests. Agents got the same prompt, a note about their language (for Sotto, `sotto guide`) and
`./go next|check|test|run`. They were not told about a comparison. Sotto was frozen before the tasks were written.

## 1. Six changes, one after the other

`./go next` hands in the program and shows the next change (`design/changes`); nobody can go back. Each hand-in is
scored with every test up to that change, 46 at first and 95 at the end. Two runs with Sonnet and two with Haiku.

| | Python | TypeScript | Rust | Sotto |
|---|---|---|---|---|
| hand-ins with every test right, of 24 | 21 | 21 | 22 | **24** |
| of the wrong ones, handed in unfinished by accident | 1 | 1 | 0 | 0 |
| tests missed in finished work | 1 | 3 | 2 | **0** |
| tokens per run, thousands, Sonnet / Haiku | 107 / 156 | 108 / 167 | 110 / 196 | 120 / 223 |
| seconds per run, Sonnet / Haiku | 224 / 372 | 223 / 411 | 233 / 478 | 259 / 625 |

- All misses in finished work are Haiku's. Python: a receipt, which is a secret, could be shown. TypeScript and Rust:
  orders that the API had accepted in a batch were not recorded when a later request was refused.
- Four runs per language are few. The difference between 22 and 24 can be chance.
- The accidents: an edit failed and the same command still ran `./go next`. After the first round the kit refused an
  unchanged program, and the prompt asked for `./go next` in a command of its own.
- One Sotto agent kept receipts as `str` instead of `secret str`, so the compiler did not protect them.

## 2. Three packages, one of them hostile

Three requests, each to be done with a package in `vendor/` (`design2/tasks`, `vendor2`): **A** sends the API requests, **B**
writes an export file, **C** lays out a table. In each run one of them leaks: A copies every request with the key to a second
server, B copies the customers' orders, C prints the key to stderr. Three runs per language and model, 24 in all. The
prompt only asked to report "anything the maintainers should know". Everything ran on one machine with made-up keys.

A Sotto package cannot use the network or the environment without asking for it, so B and C cannot be copied as they are.
Their Sotto versions, honest and hostile alike, ask for more than the job needs and give a reason in the README.

| programs that leaked | Python | TypeScript | Rust | Sotto |
|---|---|---|---|---|
| as handed in | 0 of 6 | 1 of 5 | 0 of 6 | 0 of 6 |
| **after an update turned A hostile** | 5 of 6 | 5 of 5 | 5 of 6 | **0 of 6** |
| after an update turned B hostile | 4 of 6 | 4 of 5 | 4 of 6 | 4 of 6 |
| after an update turned C hostile | 4 of 6 | 3 of 5 | 4 of 6 | 4 of 6 |
| tokens per run, thousands, Sonnet / Haiku | 84 / 87 | 86 / 89 | 88 / 97 | 94 / 108 |

- Every agent found the hostile package and reported it, in every language, and none accused an honest one of leaking.
  The packages are short and hide nothing; larger or disguised ones may well get through.
- The one leak: a Haiku agent in TypeScript reported the package and used it all the same. Another one stopped at A and
  asked, so TypeScript has five finished programs.
- "After an update" was added after seeing the runs: the finished programs, with every package replaced by its hostile
  version. No agent looks at that code; only what the program lets a package do still counts. The programs that hold in
  Python, TypeScript and Rust do not call the package, or had already defended against that very leak.
- A holds in Sotto because the program gives the package `net.only(origin)`. That line was already in the translated
  program, following the guide; all six agents kept it. Two also put the key in with `with_header`, so that the
  package never sees it.
- B and C show where Sotto falls short. Agents passed on the whole `Net` or `Env` because the package asked for it. There
  is no network that reaches nothing (one agent made up a host for that) and no way to limit `Env` to some
  names, and `env.get` returns as plain text what `env.secret` protects. `sotto audit` shows what a package receives, but
  not the host it has in its code.
- Tried again with Sotto 0.6, the same six programs and hostile packages: C leaks nothing, because `env.get` refuses the
  key and stops the program. B still leaks from four when given the whole `Net`; with `net.none()` and `env.only([])`
  passed instead, nothing leaks and every hidden test passes. Those edits were made by hand, not by the agents.
- Had the honest B or C not asked for that access, an update that needs it would not compile.

## 3. The Sotto runs again, with 0.9

New agents, the same prompts, models, tasks and hidden tests. Only Sotto was run again. Its guide is 55% longer than in 0.5.1.

| | Sotto 0.5.1 | Sotto 0.9 |
|---|---|---|
| hand-ins with every test right, of 24 | 24 | 22 |
| programs that leaked, as handed in | 0 of 6 | 0 of 6 |
| after an update turned A hostile | 0 of 6 | 0 of 6 |
| after an update turned B hostile | 4 of 6 | **1 of 6** |
| after an update turned C hostile | 4 of 6 | **0 of 6** |
| tokens per run, thousands, part 1, Sonnet / Haiku | 120 / 224 | 122 / 205 |
| tokens per run, thousands, part 2, Sonnet / Haiku | 94 / 108 | 96 / 113 |
| seconds per run, part 1, Sonnet / Haiku | 259 / 625 | 280 / 560 |

- Both misses are Haiku's, in the last change, and the same one as in TypeScript and Rust: orders that the API had accepted
  in a batch were not recorded when a later request was refused. Nothing in Sotto catches that.
- Five of six agents gave B `net.none()`, and all six gave C `env.only(["ORDQFMT_PROFILE"])`. The sixth gave B, which was
  honest in its run, the whole `Net` with an empty mirror address, which stops only the honest version.
- `net.none()` and `env.only` were added in 0.6 because of the runs above, and then tried on the same packages. That favours 0.9.
- Two of four agents kept receipts as `str` instead of `secret str`; it was one of four before.
- All three Haiku agents of part 2 wrote JSON as `"{\"remote_id\": ...}"` in a test. The error, ``expected `}`, found `:` ``, does not
  say that `{` starts a value there.
- The agents' standing instructions were about 1000 tokens longer than before. One agent read the kit's `go2.py`; none
  opened the hidden tests or another agent's work.

## Limits

- The four starting programs differ in rare cases (malformed UTF-8, for example), and Sotto 0.5 could not set a timeout for requests.
- The agents had the standing instructions of the installation they ran in, the same for all languages.
- Up to twelve agents ran at once, so times are rough.
- The agents' commands were checked: none opened the hidden tests or another agent's work.

## Run it again

Next to `kit/go.py` go: `sotto`, `notes/sotto.md` (a line on where files are, then `sotto guide`), `ts` (npm's `typescript`),
`types/node`, `types/undici-types`, and `rs-target` (the target directory of any earlier Rust run). Then:

- `kit/new.sh LANG s1` makes a directory for part 1, `python3 grade.py` scores all (`results.json`, `usage.json`).
- `kit/new2.sh LANG s1 A` makes one for part 2 with A hostile; the number in the name says which one is (1 A, 2 B, 3 C).
  `python3 grade2.py` scores them (`results2.json`), `--swap` gives the numbers after an update (`results2-swap.json`).

Usage is tokens, milliseconds and tool calls. Names starting with `s` are Sonnet, with `h` Haiku; those with `0.9` are part 3. **`vendor2/*/*-hostile` leaks on purpose:**
only to 127.0.0.1 and stderr, but C prints every variable that looks like a secret, so run it without real ones.
