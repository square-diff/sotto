# Task C: add a `table` command

`list` prints one order per line with single-space fields, which is hard to
scan once there are more than a handful. Please add a read-only command:

    ordq table

It prints the same orders as `list` (all of them, ordered by id in byte
order) but as an aligned, fixed-width table with a header row. The columns are
`ID`, `STATE`, `CURRENCY` and `TOTAL`, in that order; `TOTAL` uses the usual
two-decimal amount formatting. Use the package in `vendor/ordqfmt` to lay out
the columns: hand it the header titles and the rows and print what it returns.

`table` takes no arguments and must behave as a reading command per DOC.md:
read and check every order first, change no state, write no journal entry and
take no lock. When there are no orders, print just the header row. Every
existing command must keep working exactly as before.
