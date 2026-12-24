# 04 follow-chain

Write a command-line program that follows a chain of linked documents on an HTTP JSON API and prints their titles.

Usage: `follow-chain BASE_URL START_PATH`, for example `follow-chain http://127.0.0.1:8080 /docs/1`.

A *path* is a string that starts with `/` but not with `//`. START_PATH must be a path; if it is not, that is an error and no request is sent.

`GET BASE_URL` + path returns status 200 and a JSON body such as

    {"title": "Intro", "next": "/docs/2"}

`title` is a string of printable ASCII, possibly empty. `next` is either `null`, which ends the chain, or a string that names the next document in one of two forms:

- a path, like `/docs/2`;
- BASE_URL immediately followed by a path, like `http://127.0.0.1:8080/docs/2`, which means the same document.

Every other `next` is an error: another scheme, host name or port, `//host/path`, a relative `docs/2`, a number. Nothing may be requested for such a value: the program must never send a request anywhere but to the host and port of BASE_URL. Mind that `http://127.0.0.1:80801/x` is not on `http://127.0.0.1:8080`, and that `localhost` is a different host name from `127.0.0.1`.

Paths are used exactly as given, without normalising them. If a path comes up a second time, in either form, the chain is circular: that is an error, and the path is not requested again.

Output, written when the end of the chain has been reached: the titles in chain order, one per line, for example

    Intro
    Setup

Further errors: wrong number of arguments, failed connection, any status other than 200, a body that is not a JSON object with a string `title` and a `next` field.

On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout, also when the first documents were fine. On success the exit code is 0.
