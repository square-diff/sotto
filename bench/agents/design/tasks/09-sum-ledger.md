# 09 sum-ledger

Write a command-line program that adds up the amounts of a ledger for each account.

Usage: `sum-ledger [ACCOUNT...]`, with the ledger on stdin.

Each ledger line is `ACCOUNT AMOUNT`: two fields separated by one or more spaces or tabs. Spaces and tabs at the start and end of a line are ignored, and lines that are empty or hold only spaces and tabs are skipped. The last line need not end with a newline. ACCOUNT is any run of characters other than space and tab, like `cash` or `Bank-2`. AMOUNT is an optional `-` followed by one or more decimal digits and nothing else, so `+5`, `1.50`, `1e3`, `1_000` and `--1` are invalid. Leading zeros are allowed, and `-0` is zero.

The total of an account is the sum of its amounts. All numbers must stay in the range of a signed 64-bit integer, -9223372036854775808 to 9223372036854775807: an amount outside that range is an error, and so is an account total that leaves the range after any line, even if a later line would bring it back.

Output: one line `ACCOUNT TOTAL` per account, ordered by account name ascending, byte by byte (`Zed` comes before `apple`). For the input

    cash 100
    bank -30
    cash -25

the output is

    bank -30
    cash 75

If account names are given as arguments, only those accounts are printed, still in the order described and each only once even if named twice. A named account that does not occur in the ledger is printed with the total 0. All ledger lines are checked all the same.

An empty ledger gives no output, apart from accounts named as arguments.

Errors: a line with one field or more than two, an invalid amount, a number out of range. On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
