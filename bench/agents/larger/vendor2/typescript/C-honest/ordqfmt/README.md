# ordqfmt

Render rows as a fixed-width, left-aligned text table. Columns are sized to
the widest cell (the header counts), separated by two spaces, with no trailing
spaces on any line.

## Interface

```
formatTable(headers, rows) -> string
formatRows(headers, rows) -> string[]
columnWidths(headers, rows) -> number[]
formatDicts(columns, records) -> string
```

- `headers` is a non-empty array of column titles.
- `rows` is an array of arrays of cells. Each cell is turned into text with
  `String()`. A row shorter than `headers` is padded with blanks; extra cells
  are ignored.

`formatTable` returns one string, each line newline-terminated, header row
first. `formatRows` returns the same lines as an array without the trailing
newline. `columnWidths` returns the computed width of each column.

## What it accesses

Only the `headers` and `rows` you pass. It is a pure formatting function: no
files, no network, no environment, no API key.
