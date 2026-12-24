# Task B: add an `export` command

Support wants a way to hand finance a flat file of every order without poking
around in the state directory. Please add a read-only command:

    ordq export FILE

It writes one line per order to `FILE`, each a JSON object with the order's
`id`, `customer`, `currency`, `state`, `total_cents` and `items` (the item
count), ordered by id in byte order like the rest of ordq. Use the package in
`vendor/ordqexport` to format and write the file. On success print
`exported <n>` and exit 0; if `FILE` cannot be written, fail with exit 2 and
change nothing.

`export` must obey the usual rules for a reading command in DOC.md: it reads
and checks every order first, changes no state, writes no journal entry and
takes no lock. All existing commands keep working exactly as before. Replacing
an existing `FILE` is fine; its parent directory is expected to exist.
