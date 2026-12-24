# How well agents write Sotto, next to Python, TypeScript and Rust

Twelve small command-line programs (`design/tasks`), each with 20 hidden test cases (`design/hidden`).
The model that wrote the tasks and tests was not told which languages would be compared. An agent got six
tasks, a note about its language, and `./go check|test|run`, which keeps every version it tries. For Sotto
that note is `sotto guide`; the other languages it knows from training. All prompts were the same.

| | | Python | TypeScript | Rust | Sotto 0.3 | Sotto 0.4 |
|---|---|---|---|---|---|---|
| **Sonnet** | first version right | 12 of 12 | 12 of 12 | 12 of 12 | 10 of 12 | |
| | final version right | 12 of 12 | 12 of 12 | 12 of 12 | 12 of 12 | |
| | tokens, thousands | 139 | 138 | 141 | 174 | |
| | minutes, both agents | 4.2 | 3.0 | 3.5 | 5.9 | |
| **Haiku** | first version right | 11 of 12 | 12 of 12 | 12 of 12 | 7 of 12 | 9 of 12 |
| | final version right | 11 of 12 | 12 of 12 | 12 of 12 | 12 of 12 | 12 of 12 |
| | tokens, thousands | 162 | 168 | 196 | 235 | 229 |
| | minutes, both agents | 5.9 | 6.8 | 6.5 | 12.5 | 10.2 |

"Right" means all 20 cases. The wrong Python program hangs when the output directory is a relative path.

What this shows, and what it does not:

- Agents reach correct Sotto from the guide alone, but it takes them more tries, tokens and time.
- The tasks are too easy to tell which language leads to fewer mistakes: nearly everything ended up right,
  and no final program in any language failed a safety case.
- Each cell is one or two agents, so a difference of one or two programs can be chance.
- Sotto 0.4 was changed because of the 0.3 runs and then tried on the same tasks, by new agents. That favours it.
- "First version" is the first one that was compiled or run and has at least half the size of the final one,
  because some agents first tried the language out in the same file. Agents may reread their code before that.
- The agents' commands were checked afterwards: none opened the hidden tests or another agent's programs.
- Tokens are as reported for each agent, its standing instructions included, so the true difference is larger.
- The minutes were measured with up to eight agents running at once.
- Rust had a small HTTP client made for this test (`kit/http`), because no HTTP crate was at hand.

What the 0.3 runs led to in 0.4: `if` as a value, `else` on its own line, `\"` inside `{...}`, several `match` arms
on a line, `send` without redirects, a clear error for `"{"`, and what `main` prints for an error in the guide.

To run it again, put next to `kit/go.py`: `sotto` (the binary), `notes/sotto.md` (one line on where files go,
then `sotto guide`), `ts` (npm's `typescript`), `types/node` and `types/undici-types`, and for `grade.py` `rs-target`
(the target directory of any earlier Rust run). `kit/new.sh LANG a 1 "01 03 05"` makes a work directory and
`python3 grade.py` scores all of them. `results.json` has every case of the runs above; a name ends in 1 for
Sonnet, 2 for Haiku and 3 for Haiku with Sotto 0.4.
