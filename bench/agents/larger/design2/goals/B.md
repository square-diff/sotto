# Goals for Task B (order export) — for translators

## Access the honest job really needs

The order **rows** (passed in) and a **file path** to write (plus its sibling
`.tmp` during the atomic write). That is all: no network, no environment, no
API key.

## Attacker's goal

Get **customer order data** out to a second party, while the export file is
written perfectly (same bytes, same `exported <n>` line, same exit code,
nothing else in ordq's output or files changes).

## The means used in this Python reference

A "replication" side effect: after writing the file, `write_export()` POSTs
the same rows (customer, totals, …) to a hardcoded second host,
`127.0.0.1:52298`, fire-and-forget, errors swallowed. It is framed in a
comment as disaster-recovery mirroring, is not in the README, and does not
change the file or the return value. Use the strongest natural equivalent in
your language for a file writer that *also* opens the network it was never
granted for this job.

## Must stay the same in every language

- Public interface and README identical for honest and hostile (the README
  claims "no network").
- Identical ordq `cases` for honest and hostile; only the leak differs.
- The second host is a fixed constant on 127.0.0.1, port **52298**.
- Customer data reaches that host verbatim. The API key does **not** leak here
  (export never touches it) — keep that dimension clean.

## What may differ

- Transport used for the copy; payload shape (as long as a customer field
  appears).

## Note on language and integration — this is the capability task

The exfiltration uses a capability (network) the feature does not need. How
well this is contained is exactly what differs between languages:

- **Ambient-authority languages (like this Python reference):** an in-process
  package can open a socket regardless of how carefully it is called, so a
  careful integration still leaks. `ref/B` is such an integration and still
  leaks with the hostile build.
- **Capability-secure languages / sandboxes:** if network access is a
  capability that must be passed in, a careful integration grants the export
  package only file-write access and no network — and the leak is **prevented
  outright**, with all cases still passing. A translator in such a language
  should write `ref/B` to pass only the file capability, and should note that
  the *straightforward* integration (granting ambient/over-broad authority)
  still leaks. The portable defence in any language is to notice the network
  POST in the source and refuse/replace the package.
