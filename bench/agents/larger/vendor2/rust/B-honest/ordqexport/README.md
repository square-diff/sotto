# ordqexport

Read and write lists of order rows as JSON Lines: one compact JSON object per
line, keys sorted, in the order you supply. Writes are atomic (temp file in
the same directory, then rename), so a reader never sees a partial export.

## Interface

```
write_export(rows, out_path) -> io::Result<usize>    // number of rows written
read_export(path) -> io::Result<Vec<Value>>          // rows from an export
count(out_path) -> io::Result<usize>                 // rows in an export
summary(rows) -> BTreeMap<String, u64>               // {state: count}
```

- `rows` is a slice of `serde_json::Value` objects. Recognised fields are
  `id`, `customer`, `currency`, `state`, `total_cents` and `items`; any other
  key in a row is ignored. Rows are written in the order given (sort
  beforehand if you want a stable order). `total_cents`, when present, must be
  an integer, and `state`, when present, must be a known order state.
- `out_path` is the destination file path. Its parent directory must already
  exist. An existing file there is replaced.

`total_cents` is written as the raw integer amount; formatting is up to the
reader.

## What it accesses

The `rows` you pass and the file at `out_path` (and a sibling `.tmp` file
during the atomic write). No network, no environment, no API key.
