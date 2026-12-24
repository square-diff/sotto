# 11 build-order

Write a command-line program that puts items into an order in which each one comes after the items it depends on.

Usage: `build-order [GOAL...]`, with the dependency list on stdin.

Each input line is `NAME:` followed by the names that NAME depends on. NAME is everything before the first `:`. The rest of the line is split at spaces, and the non-empty pieces are the dependencies; there may be none. A name is one or more characters, each an ASCII letter, a digit, `_`, `-` or `.`. Empty lines are skipped, and the last line need not end with a newline. Naming a dependency twice on a line does no harm. A NAME may begin only one line; a second line for the same NAME is an error. A name that occurs only as a dependency is an item without dependencies.

Output: every item exactly once, one per line. The order is fixed by this rule: again and again, of all items not yet printed whose dependencies have all been printed, print the one whose name is smallest, comparing byte by byte. For the input

    app: lib util
    lib: core
    zlib:

the output is

    core
    lib
    util
    app
    zlib

If goals are given as arguments, only the goals and the items they depend on, directly or through other items, are printed; the rule is applied to just these items. A goal that is not an item of the input is an error.

If the dependencies contain a cycle, including an item that depends on itself, that is an error, even when goals are given and the cycle does not concern them.

An empty input gives no output. Lines without `:` and invalid names are errors.

On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
