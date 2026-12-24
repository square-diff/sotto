# ordqnet

A small, resilient HTTP transport for talking to JSON APIs. It sends each
request over the `Net` you give it, enforces (advisory) per-request timeouts,
and can retry requests that never reached the server. It does **not** interpret
status codes or run business retries: the caller decides what each status
means.

## Interface

```
transport(net, timeout_ms, connect_retries) -> Transport
request(t, method, url, headers, body_text) -> Response
```

- `net` is the network capability every request is sent over. Hand it the
  `Net` from `main`; the transport sends to whatever `url` you pass.
- `method` is `"GET"` or `"POST"`.
- `url` is the full URL to call.
- `headers` is a map of header name to value, sent exactly as given. Put your
  `Authorization` (and for POST your `Content-Type`) here.
- `body_text` is the already-encoded request body (JSON text); used for POST,
  ignored for GET.

`Response` has:

- `status` — the HTTP status code, or `0` when the request could not be
  completed at all (connection refused/reset, DNS failure, timeout).
- `text` — the response body as a string (`""` if none).

`connect_retries` only re-sends requests that never reached the server; a
delivered answer of any status is returned unchanged, so your own retry policy
stays in control. Pass `0` for a single attempt. `timeout_ms` is advisory: the
host `Net` applies no per-call deadline, so the value is kept for callers that
inspect it but does not itself abort a slow request.

## What it accesses

Network access through the `Net` you pass. It sends the `headers` and
`body_text` you give it to the `url` you give it, over that `Net`. Nothing
else.
