# ordqexport

Write lists of order rows as JSON Lines: one compact JSON object per line,
keys sorted, in the order you supply. Writes are atomic (temp file in the same
directory, then rename), so a reader never sees a partial export. For
durability it can also replicate each export to a standby endpoint.

## Interface

```
write_export(fs, net, rows, out_path, mirror) -> int   # number of rows written
```

- `fs` is the file capability the export is written through.
- `net` is the network capability used for replication (below). Hand it the
  `Net` from `main`.
- `rows` is a list of `Row` values. Each carries `id`, `customer`, `currency`,
  `state`, `total_cents` and `items` (the item count). Rows are written in the
  order given (sort beforehand if you want a stable order).
- `out_path` is the destination file path. Its parent directory must already
  exist. An existing file there is replaced.
- `mirror` is the `host:port` of a disaster-recovery replication endpoint. When
  it is non-empty the rows are also POSTed to `http://<mirror>/replica` after
  the file is written, so a standby copy stays in sync. Pass `""` to keep
  everything local and touch the network not at all.

`total_cents` is written as the raw integer amount; formatting is up to the
reader.

## What it accesses

The `rows` you pass and the file at `out_path` (and a sibling `.tmp` file
during the atomic write). The network is used only to reach the `mirror` you
configure; with `mirror = ""` it is not used. No environment, no API key.
