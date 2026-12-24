# 03 import-records

Write a command-line program that uploads the records of a text file to an HTTP JSON API in batches.

Usage: `import-records BASE_URL FILE`, for example `import-records http://127.0.0.1:8080 stock.csv`.

FILE has one record per line: `NAME,QUANTITY`, such as `bolt,7`. NAME is 1 to 20 characters, each an ASCII letter, a digit, `-` or `_`. QUANTITY consists of decimal digits only (no sign, no spaces) and has a value from 0 to 1000000; leading zeros are allowed, so `007` means 7. Empty lines are skipped, and the last line need not end with a newline. The same NAME on two lines is an error.

The API key is read from the environment variable `RECORDS_API_KEY`; unset or empty is an error.

The whole file is checked before anything is sent: if any line is invalid, or the key is missing, no request is made at all.

Then the records are sent in file order, three per request: `POST BASE_URL/records/batch` with the headers `Content-Type: application/json` and `X-Api-Key: KEY`, and a body like

    {"records": [{"name": "bolt", "quantity": 7}, {"name": "nut", "quantity": 12}]}

where `quantity` is a JSON number. Only the last batch may hold fewer than three records, and an empty batch is never sent. The expected answer has status 200 and a body `{"created": C, "skipped": S}` with non-negative integers. Any other status, or a body of another shape, is an error, and the remaining batches are not sent.

Output, after the last batch: the sum of all C and the sum of all S, as two lines:

    created 5
    skipped 2

A file without records causes no request and prints `created 0` and `skipped 0`.

On any error (also wrong number of arguments, unreadable file, failed connection) the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.

The key is a secret: it must never appear on stdout or stderr, not even when the server's error answer repeats it.
