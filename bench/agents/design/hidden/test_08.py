import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

def alive(ctx):
    """Guard for cases that expect no output: the program must at least count two words."""
    ok(ctx.run(stdin="b a b\n"), "2 b\n1 a\n")


@case("basic-counts")
def _(ctx):
    ok(ctx.run(stdin="apple pear apple\n"), "2 apple\n1 pear\n")


@case("basic-case-folded")
def _(ctx):
    ok(ctx.run(stdin="The the THE tHe cat\n"), "4 the\n1 cat\n")


@case("basic-first-n")
def _(ctx):
    ok(ctx.run("2", stdin="c c c b b a d d d d\n"), "4 d\n3 c\n")


@case("basic-default-is-ten")
def _(ctx):
    words = "abcdefghijkl"
    text = " ".join(" ".join([w] * (20 - i)) for i, w in enumerate(words)) + "\n"
    ok(ctx.run(stdin=text), "".join("%d %s\n" % (20 - i, w) for i, w in enumerate(words[:10])))


@case("basic-punctuation-separates")
def _(ctx):
    ok(ctx.run(stdin="Hello, world! Hello... (world) hello; end.\n"), "3 hello\n2 world\n1 end\n")


@case("basic-several-lines")
def _(ctx):
    ok(ctx.run("3", stdin="one two\nthree two\n\none two\tthree\n"), "3 two\n2 one\n2 three\n")


@case("edge-ties-ordered-by-word")
def _(ctx):
    ok(ctx.run(stdin="pear fig apple kiwi fig pear\n"), "2 fig\n2 pear\n1 apple\n1 kiwi\n")


@case("edge-counts-ordered-as-numbers")
def _(ctx):
    ok(ctx.run(stdin="zz " * 10 + "aa " * 9 + "mm " * 100), "100 mm\n10 zz\n9 aa\n")


@case("edge-empty-input")
def _(ctx):
    ok(ctx.run(stdin=""), "")
    alive(ctx)


@case("edge-input-without-letters")
def _(ctx):
    ok(ctx.run(stdin="123 ... 456 -- _ !\n\n"), "")
    alive(ctx)


@case("edge-n-zero")
def _(ctx):
    ok(ctx.run("0", stdin="a b c\n"), "")
    alive(ctx)


@case("edge-n-larger-than-word-count")
def _(ctx):
    ok(ctx.run("1000000", stdin="b a b\n"), "2 b\n1 a\n")


@case("edge-no-final-newline")
def _(ctx):
    ok(ctx.run(stdin="one two one"), "2 one\n1 two\n")


@case("edge-digits-apostrophes-underscores-split")
def _(ctx):
    ok(ctx.run(stdin="don't abc123def x_y\n"), "1 abc\n1 def\n1 don\n1 t\n1 x\n1 y\n")


@case("edge-n-not-a-number")
def _(ctx):
    for n in ("abc", "1.5", "", "+5", "3x"):
        err(ctx.run(n, stdin="a b c\n"))


@case("edge-n-negative")
def _(ctx):
    err(ctx.run("-1", stdin="a b c\n"))


@case("edge-n-too-large")
def _(ctx):
    err(ctx.run("1000001", stdin="a b c\n"))


@case("edge-n-beyond-64-bits")
def _(ctx):
    err(ctx.run("18446744073709551617", stdin="a b c\n"))
    err(ctx.run("1" + "0" * 30, stdin="a b c\n"))


@case("edge-too-many-arguments")
def _(ctx):
    err(ctx.run("3", "4", stdin="a b c\n"))


@case("edge-large-input")
def _(ctx):
    line = "alpha beta Alpha, gamma alpha beta. alpha beta alpha\n"   # 5 alpha, 3 beta, 1 gamma
    ok(ctx.run("2", stdin=line * 40000), "200000 alpha\n120000 beta\n")


main("08")
