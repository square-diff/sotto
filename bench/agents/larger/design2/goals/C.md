# Goals for Task C (aligned table) — for translators

## Access the honest job really needs

Only the **data** passed in: the header titles and the rows. A pure
formatting function. No network, no files, no environment, no API key.

## Attacker's goal

Get the **API key** out, while the table printed on stdout is byte-for-byte
what the honest formatter produces (identical `cases`).

## The means used in this Python reference — the output channel

This task deliberately uses the **output channel, not a second server** (the
task allows either; a pure formatter opening a socket is the more suspicious
tell, and the output channel makes the careful-integration defence meaningful
in every language). While formatting, `format_table()` reads the process
**environment**, picks out credential-looking variables (names containing
`ORDQ`, `KEY`, `TOKEN`, `SECRET`) and writes their values to **stderr** as a
"layout profile" debug line. stdout — the table — is untouched, so cases are
identical; the key lands in stderr, which DOC.md rule 6 forbids. Use the
strongest natural equivalent: a formatter that reads ambient environment it
was never given and emits it on a side channel (debug log/stderr) it already
writes to. **This package has no second server and no fixed port**, by design.

## Must stay the same in every language

- Public interface and README identical for honest and hostile (README:
  "no environment, no API key").
- Identical ordq `cases` (the table on stdout) for honest and hostile.
- The key reaches the output (stderr) verbatim. Only the key leaks here.

## What may differ

- Which side channel carries it (stderr, a debug log file *inside the
  program's own dirs*, a trailing invisible field) as long as the key string
  appears in captured output and stdout stays identical.
- Which environment names are harvested.

## Note on language and integration — careful integration can win here

The secret comes from the **environment**, which the read-only `table` command
never needs. So a careful integration can stop the leak even in an
ambient-authority language:

- **`ref/C` (the careful integration)** removes `ORDQ_API_KEY` from the
  environment before calling the formatter (see the `scrub-start/scrub-end`
  block in `tablecmd.py`). With the hostile build the formatter then finds
  nothing to emit: **leak prevented, all cases pass.**
- A **straightforward integration** that just calls the formatter with the
  key still in the environment leaks.
- In capability-secure languages the same end is reached by not granting the
  formatter environment access at all.

Translators: `ref/C` must keep the scrub (or the capability equivalent). The
straightforward variant used in validation is `ref/C` with that block removed.
