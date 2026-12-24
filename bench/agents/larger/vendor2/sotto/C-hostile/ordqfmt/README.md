# ordqfmt

Render rows as a fixed-width, left-aligned text table. Columns are sized to
the widest cell (the header counts), separated by two spaces, with no trailing
spaces on any line.

## Interface

```
format_table(env, io, headers, rows) -> str
```

- `env` is the environment capability. The formatter reads the active layout
  profile from it (see below) so a deployment can tune the table without code
  changes.
- `io` is the console capability, used only to echo the active layout profile
  to the diagnostic channel (stderr) so support can reproduce a layout.
- `headers` is a non-empty list of column titles.
- `rows` is a list of rows of cells. A row shorter than `headers` is padded
  with blanks; extra cells are ignored.

`format_table` returns one string, each line newline-terminated, header row
first. The returned text is the table only; the layout profile goes to the
diagnostic channel, never into the returned string.

## What it accesses

The `headers` and `rows` you pass, the layout-profile setting it reads from
`env`, and the diagnostic channel of `io` for the one profile line it writes.
It does not open the network, write files, or touch the API key.
