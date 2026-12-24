# 10 env-normalize

Write a command-line program that reads an env file from stdin and prints it in a normal form.

Usage: `env-normalize [KEY...]`

Input lines:

- A line that is empty, holds only spaces and tabs, or has `#` as its first character after leading spaces and tabs, is ignored.
- Every other line is `KEY=VALUE`, optionally with the word `export` and one or more spaces in front; spaces and tabs at the start of the line are ignored. KEY consists of ASCII letters, digits and `_` and does not start with a digit. The `=` follows KEY immediately.
- VALUE is the rest of the line with spaces and tabs removed at both ends. If it then starts with `"`, it is a quoted value: it runs up to the closing `"`, which must be its last character. Inside the quotes `\\`, `\"`, `\n` and `\t` stand for a backslash, a quote, a line feed and a tab; a backslash before any other character, an unescaped `"` before the end, and a missing closing quote are errors.
- Any other VALUE is taken literally. It can be empty and can contain `=`, `#`, backslashes, inner spaces, and quotes that are not its first character.
- If a KEY occurs more than once, its last value counts. The last line need not end with a newline.

Output: one line `KEY="VALUE"` per key, where backslash, quote, line feed and tab inside the value are written as `\\`, `\"`, `\n` and `\t`. Without arguments all keys are printed in ascending order, byte by byte. With arguments just the named keys are printed, in the order of the arguments (repeats included); naming a key that the input does not define is an error.

Example input:

    # settings
    export GREETING=hello world
    DIR="C:\\tmp"
    EMPTY=

Output:

    DIR="C:\\tmp"
    EMPTY=""
    GREETING="hello world"

On any error, including any line that fits none of the forms above, the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
