import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

MAX = 9223372036854775807
MIN = -MAX - 1
THREE = "cash 10\nbank 7\ncard 3\n"


def alive(ctx):
    """Guard for cases that expect no output: the program must at least add two lines."""
    ok(ctx.run(stdin="a 1\na 2\n"), "a 3\n")


@case("basic-sums")
def _(ctx):
    ok(ctx.run(stdin="cash 100\ncash 50\ncash 1\n"), "cash 151\n")


@case("basic-ordered-by-account")
def _(ctx):
    ok(ctx.run(stdin="pear 1\napple 2\nfig 3\npear 10\n"), "apple 2\nfig 3\npear 11\n")


@case("basic-negative-amounts")
def _(ctx):
    ok(ctx.run(stdin="cash 100\nbank -30\ncash -25\nbank -70\n"), "bank -100\ncash 75\n")


@case("basic-total-zero")
def _(ctx):
    ok(ctx.run(stdin="a 5\na -5\nb -3\nb 3\n"), "a 0\nb 0\n")


@case("basic-only-named-accounts")
def _(ctx):
    ok(ctx.run("card", "bank", stdin=THREE), "bank 7\ncard 3\n")


@case("basic-large-amounts")
def _(ctx):
    ok(ctx.run(stdin="a 4000000000\na 4000000000\nb -123456789012345678\n"),
       "a 8000000000\nb -123456789012345678\n")


@case("edge-empty-input")
def _(ctx):
    ok(ctx.run(stdin=""), "")
    alive(ctx)


@case("edge-blanks-and-empty-lines")
def _(ctx):
    ok(ctx.run(stdin="\n  cash   10  \n \t \ncash\t5\n\tbank \t 7\t\n"), "bank 7\ncash 15\n")


@case("edge-no-final-newline")
def _(ctx):
    ok(ctx.run(stdin="cash 10\nbank 7"), "bank 7\ncash 10\n")


@case("edge-leading-zeros-and-minus-zero")
def _(ctx):
    ok(ctx.run(stdin="a 007\nb -0\nc -010\nd 000\n"), "a 7\nb 0\nc -10\nd 0\n")


@case("edge-names-in-byte-order")
def _(ctx):
    ok(ctx.run(stdin="apple 1\nZed 2\n_x 3\nBob 4\n10 5\n9 6\n"),
       "10 5\n9 6\nBob 4\nZed 2\n_x 3\napple 1\n")


@case("edge-named-account-not-in-ledger")
def _(ctx):
    ok(ctx.run("ghost", "cash", stdin=THREE), "cash 10\nghost 0\n")
    ok(ctx.run("ghost", stdin=""), "ghost 0\n")


@case("edge-account-named-twice")
def _(ctx):
    ok(ctx.run("cash", "bank", "cash", stdin=THREE), "bank 7\ncash 10\n")


@case("edge-named-accounts-all-lines-checked")
def _(ctx):
    err(ctx.run("cash", stdin="cash 1\nbank x\n"))


@case("edge-int64-limits-accepted")
def _(ctx):
    ok(ctx.run(stdin="a %d\nb %d\nc %d\nc -1\n" % (MAX, MIN, MIN + 1)),
       "a %d\nb %d\nc %d\n" % (MAX, MIN, MIN))


@case("edge-amount-beyond-int64")
def _(ctx):
    err(ctx.run(stdin="a %d\n" % (MAX + 1)))
    err(ctx.run(stdin="a %d\n" % (MIN - 1)))
    err(ctx.run(stdin="a 18446744073709551617\n"))
    err(ctx.run(stdin="a 1" + "0" * 30 + "\n"))


@case("edge-total-beyond-int64")
def _(ctx):
    err(ctx.run(stdin="a %d\na 1\n" % MAX))
    err(ctx.run(stdin="a %d\na -1\n" % MIN))
    ok(ctx.run(stdin="a %d\nb 1\n" % MAX), "a %d\nb 1\n" % MAX)


@case("edge-total-out-of-range-for-a-moment")
def _(ctx):
    err(ctx.run(stdin="a %d\na 1\na -1\n" % MAX))


@case("edge-invalid-amount")
def _(ctx):
    for amount in ("+5", "1.50", "1e3", "1_000", "--1", "-", "5-", "0x10"):
        err(ctx.run(stdin="a 1\na %s\n" % amount))


@case("edge-wrong-number-of-fields")
def _(ctx):
    err(ctx.run(stdin="a 1\nb 1 2\n"))
    err(ctx.run(stdin="a 1\nb\n"))


main("09")
