# 08 word-freq

Write a command-line program that prints the most frequent words of a text.

Usage: `word-freq [N]`. The text is read from stdin; N is the number of words to print and defaults to 10.

A word is a longest possible run of ASCII letters (`A` to `Z`, `a` to `z`). Every other byte separates words, whether it is white space, a digit, punctuation, an apostrophe or an underscore: `don't` holds the words `don` and `t`, and `abc123def` holds `abc` and `def`. The uppercase letters `A` to `Z` are turned into lowercase before counting, so `The` and `the` are the same word.

Output: one line `COUNT WORD` per word, with a single space, ordered by count, highest first; words with the same count are ordered ascending, byte by byte. Only the first N lines of this order are printed; if the text has fewer than N different words, all are printed. For the input `the cat and the hat. The END` and N = 3:

    3 the
    1 and
    1 cat

N must consist of decimal digits only and have a value from 0 to 1000000. With N = 0 nothing is printed. Everything else is an error: `-1`, `+5`, `abc`, `1.5`, an empty argument, or a larger number, however many digits it has. More than one argument is an error too.

An empty input, or one without any letter, gives no output and exit code 0. The input need not end with a newline, and it can be several megabytes long.

On any error the program exits with code 1, writes exactly one line to stderr that starts with `error: `, and writes nothing to stdout. On success the exit code is 0.
