# 05 unpack-bundle

Write a command-line program that unpacks a text bundle into a directory.

Usage: `unpack-bundle BUNDLE DEST`

BUNDLE is a text file that holds several files:

    == notes/todo.txt
    buy milk
    call bob
    == readme.txt
    hello

A line that starts with `== ` (two equals signs and a space) is a header; the rest of that line is the PATH of a file, relative to DEST. The lines after a header, up to the next header or the end of the bundle, are the content of that file. Each content line is written followed by `\n`, even if the last line of the bundle has no final newline. A header without content lines gives an empty file. A line that starts with `==` but not with `== ` is content. Any line before the first header, even an empty one, is an error.

PATH consists of components separated by `/`. It is rejected if it is empty, contains a backslash, or has a component that is empty, `.` or `..`; so `/etc/x`, `a//b`, `a/`, `./a` and `a/../b` are all errors. The same PATH twice is an error, and so is a PATH that another PATH uses as a directory (`a` together with `a/b`).

The whole bundle is checked before anything is written: on any error nothing is created or changed, not even DEST.

On success DEST and all needed directories are created if missing (DEST itself may be several levels deep), a file that already exists at a PATH is overwritten, and everything else in DEST is left alone. An empty bundle just creates DEST. It is an error if DEST exists and is not a directory.

Output: one line `wrote PATH` per file, in bundle order; for the bundle above

    wrote notes/todo.txt
    wrote readme.txt

On any error (also wrong number of arguments or an unreadable BUNDLE) the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
