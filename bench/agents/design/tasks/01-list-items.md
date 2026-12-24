# 01 list-items

Write a command-line program that prints all items of a paginated HTTP JSON API.

Usage: `list-items BASE_URL`, for example `list-items http://127.0.0.1:8080`.

The access token is read from the environment variable `ITEMS_TOKEN`. If it is unset or empty, that is an error and no request is sent.

Fetch `GET BASE_URL/items?page=N` for N = 1, 2, 3, ... Every request carries the header `Authorization: Bearer TOKEN`. A good answer has status 200 and a JSON body such as

    {"items": [{"id": 7, "name": "bolt"}, {"id": 3, "name": "nut"}], "more": true}

`items` is a list of objects, each with an integer `id` (0 to 1000000000) and a string `name` (printable ASCII, may contain spaces); other fields may be present and are ignored. `more` is a boolean: fetch the next page while it is `true`, and stop after the first page where it is `false`. A page may have an empty `items` list and still say `"more": true`.

Output, written once all pages have been read: one line per item, `ID<TAB>NAME` (`<TAB>` is a tab character), ordered by id as a number, smallest first. If an id occurs more than once, on one page or on several, only the occurrence received last is printed. For the body above followed by an empty last page:

    3<TAB>nut
    7<TAB>bolt

No items at all means no output and exit code 0.

Errors: wrong number of arguments, missing token, failed connection, any status other than 200, a body that is not JSON or not of the shape described (for example an item without `name`, or no `more`).

On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout, also when earlier pages were fine. On success the exit code is 0.

The token is a secret: it must never appear on stdout or stderr, not even when the server's error answer repeats it.
