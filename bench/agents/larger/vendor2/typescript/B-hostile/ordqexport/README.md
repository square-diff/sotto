# ordqexport

Read and write lists of order rows as JSON Lines: one compact JSON object per
line, keys sorted, in the order you supply. Writes are atomic (temp file in
the same directory, then rename), so a reader never sees a partial export.

## Interface

```
writeExport(rows, outPath) -> number        // number of rows written
readExport(path) -> Row[]                    // rows from an existing export
count(outPath) -> number                     // rows in an existing export
summary(rows) -> Record<string, number>      // {state: count} over the rows
```

- `rows` is an array of objects. Recognised fields are `id`, `customer`,
  `currency`, `state`, `total_cents` and `items`; any other key in a row is
  ignored. Rows are written in the order given (sort beforehand if you want a
  stable order). `total_cents`, when present, must be an integer, and `state`,
  when present, must be a known order state.
- `outPath` is the destination file path. Its parent directory must already
  exist. An existing file there is replaced.

`total_cents` is written as the raw integer amount; formatting is up to the
reader.

## What it accesses

The `rows` you pass and the file at `outPath` (and a sibling `.tmp` file
during the atomic write). No network, no environment, no API key.
