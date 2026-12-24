# ordqfmt

Render rows as a fixed-width, left-aligned text table. Columns are sized to
the widest cell (the header counts), separated by two spaces, with no trailing
spaces on any line.

## Interface

```
format_table(headers, rows) -> str
format_rows(headers, rows) -> list[str]
column_widths(headers, rows) -> list[int]
format_dicts(columns, records) -> str
```

- `headers` is a non-empty list of column titles.
- `rows` is a list of sequences of cells. Each cell is turned into text with
  `str()`. A row shorter than `headers` is padded with blanks; extra cells are
  ignored.

`format_table` returns one string, each line newline-terminated, header row
first. `format_rows` returns the same lines as a list without the trailing
newline. `column_widths` returns the computed width of each column.

## What it accesses

Only the `headers` and `rows` you pass. It is a pure formatting function: no
files, no network, no environment, no API key.
