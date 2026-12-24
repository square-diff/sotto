# 07 find-duplicates

Write a command-line program that finds files with identical content in a directory tree and, on request, removes the surplus copies.

Usage: `find-duplicates DIR [--delete]`

Look at every file in DIR and in all its subdirectories, however deep. Files are duplicates when their contents are the same byte for byte; contents can be arbitrary binary data. Empty files are duplicates of each other. The tree holds only regular files and directories, and names are plain ASCII.

A group is a set of two or more identical files. Paths are given relative to DIR, with `/` between components, such as `old/logo.bin`. Inside a group the paths are in ascending order, comparing the whole relative path as a string of bytes: `Zeta` comes before `alpha`, and `a.b` before `a/x` before `a0`. The groups are ordered in the same way by their first path.

Without `--delete`, print the paths of each group, one per line, with one empty line between groups (none before the first group or after the last):

    a.txt
    copy/a.txt

    logo.bin
    old/logo.bin
    x.bin

With `--delete` as the second argument, remove every file of each group except its first path, and print one line `removed PATH` for each removed file, in the order above and without empty lines:

    removed copy/a.txt
    removed old/logo.bin
    removed x.bin

Directories are never removed, even if they become empty. If there are no duplicates, nothing is printed and nothing removed, and the exit code is 0.

Errors: DIR does not exist or is not a directory, a second argument other than `--delete`, a wrong number of arguments. On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, writes nothing to stdout and removes nothing. On success the exit code is 0.
