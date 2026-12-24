import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

def alive(ctx):
    """Guard for cases that expect no output: the program must at least print one pair."""
    ok(ctx.run(stdin="A=1\n"), 'A="1"\n')


@case("basic-pairs")
def _(ctx):
    ok(ctx.run(stdin="A=1\nB=two\n"), 'A="1"\nB="two"\n')


@case("basic-ordered-by-key")
def _(ctx):
    ok(ctx.run(stdin="ZED=1\nALPHA=2\nMID_3=x\n"), 'ALPHA="2"\nMID_3="x"\nZED="1"\n')


@case("basic-quoted-value")
def _(ctx):
    ok(ctx.run(stdin='NAME="hello world"\nB="x"\n'), 'B="x"\nNAME="hello world"\n')


@case("basic-comments-and-blank-lines")
def _(ctx):
    ok(ctx.run(stdin="# comment\n\nA=1\n   \n \t# indented comment\nB=2\n"), 'A="1"\nB="2"\n')


@case("basic-export")
def _(ctx):
    ok(ctx.run(stdin="export A=1\nexport   B=two words\n  export C=3\n"),
       'A="1"\nB="two words"\nC="3"\n')


@case("basic-named-keys-in-argument-order")
def _(ctx):
    ok(ctx.run("C", "A", stdin="A=1\nB=2\nC=3\n"), 'C="3"\nA="1"\n')


@case("edge-empty-input")
def _(ctx):
    ok(ctx.run(stdin=""), "")
    alive(ctx)
    ok(ctx.run(stdin="# nothing here\n\n"), "")


@case("edge-empty-value")
def _(ctx):
    ok(ctx.run(stdin='A=\nB=""\nC=   \n'), 'A=""\nB=""\nC=""\n')


@case("edge-literal-value-trimmed")
def _(ctx):
    ok(ctx.run(stdin="A=  hello   big  world \t\n\tB=\tx\n"), 'A="hello   big  world"\nB="x"\n')


@case("edge-quoted-value-keeps-spaces")
def _(ctx):
    ok(ctx.run(stdin='A= "  x  " \nB="\t"\n'), 'A="  x  "\nB="\\t"\n')


@case("edge-escapes-in-quoted-value")
def _(ctx):
    line = r'A="a\tb\nc\\d\"e"' + "\n"
    ok(ctx.run(stdin=line), line)


@case("edge-literal-backslash-and-quote")
def _(ctx):
    ok(ctx.run(stdin=r'A=a\b"c\n' + "\n" + "B=it's\n"), r'A="a\\b\"c\\n"' + "\n" + 'B="it\'s"\n')


@case("edge-equals-and-hash-in-value")
def _(ctx):
    ok(ctx.run(stdin='A=b=c\nB=x # not a comment\nC=#1\nD="a=b #c"\n'),
       'A="b=c"\nB="x # not a comment"\nC="#1"\nD="a=b #c"\n')


@case("edge-repeated-key-last-wins")
def _(ctx):
    ok(ctx.run(stdin="A=1\nB=2\nA=3\nA=4\n"), 'A="4"\nB="2"\n')


@case("edge-no-final-newline")
def _(ctx):
    ok(ctx.run(stdin="A=1\nB=2"), 'A="1"\nB="2"\n')


@case("edge-keys-in-byte-order")
def _(ctx):
    ok(ctx.run(stdin="a=1\n_b=2\nB=3\nA1=4\nAA=5\n"), 'A1="4"\nAA="5"\nB="3"\n_b="2"\na="1"\n')


@case("edge-key-named-twice-or-missing")
def _(ctx):
    ok(ctx.run("A", "B", "A", stdin="A=1\nB=2\n"), 'A="1"\nB="2"\nA="1"\n')
    err(ctx.run("A", "NOPE", stdin="A=1\nB=2\n"))


@case("edge-unknown-escape")
def _(ctx):
    err(ctx.run(stdin='A=1\nB="a\\qb"\n'))
    err(ctx.run(stdin='A=1\nB="a\\rb"\n'))


@case("edge-broken-quotes")
def _(ctx):
    for value in ('"abc', '"a"b"', '"a" # comment', '"abc\\"', '"'):
        err(ctx.run(stdin="A=1\nB=%s\n" % value))


@case("edge-invalid-line")
def _(ctx):
    for line in ("1A=x", "A-B=x", "A B=x", "A =x", "=x", "JUSTAKEY", "export"):
        err(ctx.run(stdin="A=1\n%s\n" % line))


main("10")
