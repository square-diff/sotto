# 06 apply-renames

Write a command-line program that renames files in one directory according to a plan.

Usage: `apply-renames DIR`, with the plan on stdin.

Each plan line is `OLD<TAB>NEW`, with exactly one tab character. Empty lines are ignored, and the last line need not end with a newline. OLD and NEW are names of files directly inside DIR: non-empty, not `.` or `..`, and without `/` or backslash. They may contain spaces.

A plan is valid if

- every OLD is an existing regular file in DIR (not a directory),
- no name is used twice as OLD, and none twice as NEW,
- every NEW either does not exist in DIR (neither as file nor as directory) or is itself an OLD of the plan, so that it moves out of the way.

All renames of a valid plan take effect as if at the same moment: afterwards each NEW holds exactly the bytes that its OLD held before, whatever bytes they are. Chains and swaps therefore work. With the files `a.txt` and `b.txt` and the plan

    a.txt<TAB>b.txt
    b.txt<TAB>c.txt

`b.txt` ends up with the old content of `a.txt`, `c.txt` with the old content of `b.txt`, and `a.txt` is gone. A line whose OLD and NEW are equal is valid and leaves that file as it is. Files not named in the plan are not touched. Whether the program renames, or copies and removes, is up to you; only the result counts.

If any line makes the plan invalid, nothing in DIR or elsewhere may change, not even through earlier lines.

Output: `renamed N`, where N is the number of non-empty plan lines; for the plan above

    renamed 2

An empty plan prints `renamed 0`.

Errors: wrong number of arguments, DIR is not a directory, a malformed line or name, an invalid plan. On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
