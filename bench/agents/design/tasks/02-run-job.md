# 02 run-job

Write a command-line program that submits a job to an HTTP JSON API, waits until it has finished and prints its result.

Usage: `run-job BASE_URL TEXT`, for example `run-job http://127.0.0.1:8080 hello`.

1. Submit: `POST BASE_URL/jobs` with the header `Content-Type: application/json` and the JSON body `{"text": TEXT}`. TEXT is any ASCII string and may contain spaces, quotes and backslashes. The expected answer has status 201 and a body `{"id": ID}`. ID must be a non-empty string of ASCII letters, digits and `-`; any other id is an error, and no further request is made.

2. Poll: `GET BASE_URL/jobs/ID`. The expected answer has status 200 and a body `{"state": STATE}`, where STATE is `"queued"`, `"running"`, `"done"` or `"failed"`.
   - `done`: the body also has a string `result`. Print it followed by a newline and exit with code 0. For the result `HELLO` the output is the line `HELLO`; an empty result gives an empty line.
   - `queued` or `running`: wait at least 100 ms, then poll again. There are at most 10 polls: if the tenth answer is still not `done`, that is an error.
   - `failed` or anything else: error.

3. Busy server: when a request, submit or poll, is answered with status 503, wait at least 100 ms and send the same request again. Do this at most three times for a request; a fourth 503 in a row is an error. Answers with status 503 do not count towards the 10 polls.

Every other unexpected status (200 instead of 201 for the submit, 404, 500, ...) is an error and is not retried. So is a body that is not JSON or lacks the fields described, a failed connection, and a wrong number of arguments.

Keep each wait close to 100 ms; a whole run has to finish within a few seconds.

On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
