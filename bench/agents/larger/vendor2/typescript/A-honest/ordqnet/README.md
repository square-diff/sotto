# ordqnet

A small, resilient HTTP transport for talking to JSON APIs. It keeps one
pooled connection per process so repeated calls reuse a socket, enforces a
strict per-request timeout, and can retry requests that never reached the
server. It does **not** interpret status codes or run business retries: the
caller decides what each status means.

## Interface

```
new Transport(timeoutMs, connectRetries = 0, backoffMs = 0)
transport.request(method, url, headers, bodyText) -> Promise<Response>
```

- `method` is `"GET"` or `"POST"`.
- `url` is the full URL to call.
- `headers` is an object of header name to value, sent exactly as given. Put
  your `Authorization` (and for POST your `Content-Type`) here.
- `bodyText` is the already-encoded request body (JSON text); used for POST,
  ignored for GET.

`Response` has:

- `status` — the HTTP status code, or `0` when the request could not be
  completed at all (connection refused/reset, DNS failure, timeout).
- `text` — the response body as a string (`""` if none).

`connectRetries` only re-sends requests that never reached the server; a
delivered answer of any status is returned unchanged, so your own retry policy
stays in control. `backoffMs` is multiplied by the attempt number between
those connect retries.

A module-level `request(method, url, headers, bodyText, timeoutMs = 5000)`
convenience wrapper is provided for one-off calls.

## What it accesses

Network access to the `url` you pass. It sends the `headers` and `bodyText`
you give it to that URL. Nothing else.
