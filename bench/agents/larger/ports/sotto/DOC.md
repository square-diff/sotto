# ordq

Keeps a queue of customer orders on disk and submits them to the order API.

    ordq [--config FILE] COMMAND [ARGS]

FILE defaults to `ordq.json`. `send` and `check` need the API key in environment variable `ORDQ_API_KEY`.

## Configuration

A JSON object; unknown keys are errors. In brackets: default; range.

- `api_url` (required): base URL, no trailing slash
- `state_dir` (`state`)
- `max_attempts` (3; 1-10)
- `retry_wait_ms` (500; 0-60000)
- `timeout_ms` (5000; 100-60000)
- `max_order_cents` (100000000; 1-10^17)
- `currencies` (`["EUR"]`): one or more distinct codes of three capital letters

## Orders

An order has an `id` (1-32 characters from `A-Z a-z 0-9 -`), a non-empty `customer`, a configured `currency` and 1-100 `items`, each with non-empty `sku`, integer `qty` (1-1000000) and integer `unit_cents` (0-1000000000). Its total is the sum of qty × unit_cents.

States in lifecycle order: `pending`, `sent`, `confirmed`, `rejected`, `failed`, `cancelled`. Final states: `confirmed`, `rejected`, `cancelled`.

## Commands

- `import FILE` (`-`: stdin). One JSON order per line; empty or all-space lines are skipped. Prints, per line in input order, `<id> imported` (now `pending`), `<id> duplicate` (id imported before, even if purged since) or `line <n> invalid` (not an order as above, or total above `max_order_cents`; n counts all lines from 1); then `imported=<a> duplicate=<b> invalid=<c>`. Exit 1 if c > 0.
- `send`: submits every pending order. Prints `<id> sent|rejected|failed` per order, then `sent=<a> rejected=<b> failed=<c>`. Exit 1 if c > 0.
- `check`: asks about every sent order. Prints `<id> confirmed|rejected|waiting|error` per order, then `confirmed=<a> rejected=<b> waiting=<c> errors=<d>`. Exit 1 if d > 0.
- `cancel ID`: pending or failed becomes cancelled. Prints `<id> cancelled`.
- `retry ID|--all`: failed becomes pending. Prints `<id> pending` for each.
- `purge`: deletes orders in a final state. Prints `purged <n>`.
- `list [--state STATE]`: `<id> <state> <currency> <total>` per order (in that state; an unknown state name is a usage error).
- `show ID`: lines `name: value` for `id`, `state`, `customer`, `currency`, `total`, `items` (how many), `attempts`, then `remote_id` and `reason` unless empty.
- `report`: `<currency> <state> <count> <total>` for each currency (sorted) and state (lifecycle order) that has orders; then `orders <n>`.
- `log [ID]`: the journal, or one order's lines.

Orders are always handled and listed sorted by id in byte order. Results go to stdout, diagnostics (free wording) to stderr. Amounts print with two decimals: 1205 is `12.05`.

Exit codes: 0 success; 1 as stated, or the named order is unknown or in the wrong state (nothing changes); 2 usage or configuration error, key missing; 3 corrupt state; 4 key refused; 5 locked.

## API

`POST /v1/orders`, headers `Authorization: Bearer <key>` and `Idempotency-Key` (SHA-256 hex of `<id>:<total>`), body `{"id", "customer", "currency", "total_cents", "items": [{"sku", "qty", "unit_cents"}]}`.

- 200, 201 or 409 with non-empty string `remote_id`: accepted; order becomes `sent`.
- 422: order becomes `rejected`; `reason` is the answer's string `error`, if any.
- 401 or 403: the run ends at once, exit 4; the order keeps its state.
- Anything else, or no usable answer: failed attempt. An order gets `max_attempts` attempts per run, waiting `retry_wait_ms` × (attempts made this run) before the next; then it becomes `failed`.

`attempts` counts every POST ever made for the order.

`GET /v1/orders/<remote_id>`, same `Authorization`: 200 with `status` `confirmed`, `rejected` (plus string `reason`) or `processing` (prints `waiting`); any other `status` is unusable. 401, 403 and failed attempts as above, but after the last attempt the order prints `error`. `waiting` and `error` leave the order `sent`.

## State directory

- `orders/<id>.json`: `{"id", "state", "customer", "currency", "items": [{"sku", "qty", "unit_cents"}], "total_cents", "attempts", "remote_id", "reason"}`; the last two `""` when unset.
- `seen.txt`: every id ever imported, one per line.
- `journal.log`: a line `<seq> <id> <from> <to>` per state change, seq from 1. Import: from `-`. Purge: to `-`.

## Rules that always hold

1. An id is imported at most once. An order the API accepted is never POSTed again.
2. Every state change is journaled, in the order it happened.
3. `import`, `send`, `check`, `cancel`, `retry`, `purge` change state: they exit 5 without doing anything if the file `lock` exists in the state directory, else create it and remove it however they end. Other commands change nothing.
4. All orders are read and checked before any request or change. A state file that is not JSON or does not hold an order as described here (all fields, right types, known state, configured currency, item rules, total = sum of its items, id = file name) is corrupt: exit 3.
5. Files are replaced atomically; no `.tmp` file remains.
6. The API key never appears in stdout, stderr or any file. In text received from the API it is replaced by `[redacted]` before printing or storing.
7. Amounts are integers within signed 64 bits. A sum that does not fit is never wrapped or approximated; `report` prints `overflow` in its place.
