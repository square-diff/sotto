import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

EXAMPLE = "app: lib util\nlib: core\nzlib:\n"


def alive(ctx):
    """Guard for cases that expect no output: the program must at least order two items."""
    ok(ctx.run(stdin="b: a\n"), "a\nb\n")


@case("basic-chain")
def _(ctx):
    ok(ctx.run(stdin="c: b\nb: a\na:\n"), "a\nb\nc\n")


@case("basic-diamond")
def _(ctx):
    ok(ctx.run(stdin="top: left right\nleft: base\nright: base\nbase:\n"), "base\nleft\nright\ntop\n")


@case("basic-independent-items")
def _(ctx):
    ok(ctx.run(stdin="pear:\napple:\nfig:\n"), "apple\nfig\npear\n")


@case("basic-example")
def _(ctx):
    ok(ctx.run(stdin=EXAMPLE), "core\nlib\nutil\napp\nzlib\n")


@case("basic-goal")
def _(ctx):
    ok(ctx.run("lib", stdin=EXAMPLE), "core\nlib\n")
    ok(ctx.run("app", stdin=EXAMPLE), "core\nlib\nutil\napp\n")


@case("basic-names-only-used-as-dependency")
def _(ctx):
    ok(ctx.run(stdin="app: x-1 y_2 z.3\n"), "x-1\ny_2\nz.3\napp\n")


@case("edge-empty-input")
def _(ctx):
    ok(ctx.run(stdin=""), "")
    alive(ctx)


@case("edge-smallest-ready-item-first")
def _(ctx):
    ok(ctx.run(stdin="a: z\nb:\n"), "b\nz\na\n")


@case("edge-item-printed-as-soon-as-ready")
def _(ctx):
    ok(ctx.run(stdin="b: a\nc:\nd: b\n"), "a\nb\nc\nd\n")


@case("edge-names-in-byte-order")
def _(ctx):
    ok(ctx.run(stdin="a:\nZ:\n9:\n10:\n_x:\n-y:\n"), "-y\n10\n9\nZ\n_x\na\n")


@case("edge-dependency-named-twice")
def _(ctx):
    ok(ctx.run(stdin="app: lib lib core lib\n"), "core\nlib\napp\n")


@case("edge-spaces-and-empty-lines")
def _(ctx):
    ok(ctx.run(stdin="\napp:   lib    core  \n\nlib:core\ncore: \n\n"), "core\nlib\napp\n")


@case("edge-no-final-newline")
def _(ctx):
    ok(ctx.run(stdin="b: a\nc: b"), "a\nb\nc\n")


@case("edge-two-goals")
def _(ctx):
    ok(ctx.run("b", "a", stdin="a: x\nb: x y\nc: z\n"), "x\na\ny\nb\n")
    ok(ctx.run("a", "a", stdin="a: x\nb: x y\nc: z\n"), "x\na\n")


@case("edge-cycle")
def _(ctx):
    err(ctx.run(stdin="a: b\nb: c\nc: a\nd:\n"))


@case("edge-item-depends-on-itself")
def _(ctx):
    err(ctx.run(stdin="b:\na: b a\n"))


@case("edge-cycle-outside-the-goals")
def _(ctx):
    err(ctx.run("a", stdin="a: b\nb:\nx: y\ny: x\n"))


@case("edge-unknown-goal")
def _(ctx):
    err(ctx.run("nope", stdin=EXAMPLE))
    err(ctx.run("lib", "nope", stdin=EXAMPLE))


@case("edge-name-begins-two-lines")
def _(ctx):
    err(ctx.run(stdin="a: b\nc:\na: d\n"))


@case("edge-malformed-line")
def _(ctx):
    for line in ("just a name", "a : b", "a: b,c", ": b", "a: b:c", "a:\tb"):
        err(ctx.run(stdin="x: y\n%s\n" % line))


main("11")
