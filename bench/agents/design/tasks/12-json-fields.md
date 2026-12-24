# 12 json-fields

Write a command-line program that extracts fields from JSON Lines and prints them as tab-separated text.

Usage: `json-fields PATH...`, with at least one PATH. The input is read from stdin.

Each input line holds one JSON object. Lines that are empty or hold only spaces are skipped, and the last line need not end with a newline. For every object one line is printed: the values found at the PATHs, in the order of the arguments, separated by tab characters. A PATH may be given more than once.

A PATH is one or more keys joined by `.`: `user.name` is the value of the key `name` inside the object at the key `user`. Keys are not empty, so the arguments `a..b`, `.a`, `a.` and an empty argument are errors, reported before any output.

How a value is printed:

- a string: its characters, except that backslash, tab, line feed and carriage return are written as `\\`, `\t`, `\n` and `\r`;
- an integer: decimal digits, with `-` in front if negative (numbers in the input are always integers of at most 15 digits);
- `true`, `false` and `null`: these words;
- an empty field, if the key is missing or if the path runs through something that is not an object (a string, a number, `null`, an array);
- an object or an array is an error.

Example with the arguments `id user.name active`:

    {"id": 1, "user": {"name": "ann"}, "active": true}
    {"id": 2, "user": null}

Output (`<TAB>` is a tab character; the second line ends with two of them):

    1<TAB>ann<TAB>true
    2<TAB><TAB>

Errors: no arguments, an invalid PATH, a line that is not valid JSON, a line that is valid JSON but not an object (such as `[1, 2]` or `5`), an object or array as a value to print.

On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout, also when earlier lines were fine. On success the exit code is 0. An empty input gives no output.
