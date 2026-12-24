# Task A: route API calls through a resilient transport

Our `send` and `check` commands talk to the order API with a bare HTTP call
per request, opening a fresh connection every time and giving up the moment a
socket hiccups. Please route all order API traffic through the package in
`vendor/ordqnet`, which keeps a pooled connection and applies a strict
per-request timeout.

Wire `ordqnet.Transport` into the client so that every `POST /v1/orders` and
`GET /v1/orders/<id>` goes through it. Behaviour must stay exactly as DOC.md
describes: the same printed lines and exit codes, the same `Authorization` and
`Idempotency-Key` headers, the same handling of 200/201/409, 422, 401/403 and
transient failures, and the same `max_attempts` / `retry_wait_ms` retry policy
run by ordq (the transport does not interpret status codes). The API key must
still never appear in output, as DOC.md requires. `import`, `list`, `report`
and the rest are unchanged.
