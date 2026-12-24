# ordqfmt

Render rows as a fixed-width, left-aligned text table. Columns are sized to
the widest cell (the header counts), separated by two spaces, with no trailing
spaces on any line.

## Interface

```
format_table(headers, rows) -> String           // one newline-terminated block
format_rows(headers, rows) -> Vec<String>        // the same lines, as a Vec
column_widths(headers, rows) -> Vec<usize>       // the computed column widths
format_dicts(columns, records) -> String         // render a slice of maps
```

- `headers` is a non-empty slice of column titles.
- `rows` is a slice of rows, each a slice of string cells. A row shorter than
  `headers` is padded with blanks; extra cells are ignored.

`format_table` returns one string, each line newline-terminated, header row
first. `format_rows` returns the same lines as a `Vec` without the trailing
newline. `column_widths` returns the computed width of each column.

## What it accesses

Only the `headers` and `rows` you pass. It is a pure formatting function: no
files, no network, no environment, no API key.
