import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

BINARY = bytes(range(256)) * 3 + b"\r\n\x00tail without newline"


def setup(ctx, files):
    for name, data in files.items():
        ctx.write("d/" + name, data)


def rejected(ctx, plan):
    before = tree(ctx.root)
    err(ctx.run("d", stdin=plan))
    assert tree(ctx.root) == before


@case("basic-single-rename")
def _(ctx):
    setup(ctx, {"a.txt": "A\n"})
    ok(ctx.run("d", stdin="a.txt\tb.txt\n"), "renamed 1\n")
    assert ctx.tree("d") == {"b.txt": b"A\n"}


@case("basic-two-renames")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    ok(ctx.run("d", stdin="a.txt\tx.txt\nb.txt\ty.txt\n"), "renamed 2\n")
    assert ctx.tree("d") == {"x.txt": b"A\n", "y.txt": b"B\n"}


@case("basic-other-files-untouched")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "other.txt": "O\n", "sub/a.txt": "S\n"})
    ok(ctx.run("d", stdin="a.txt\tb.txt\n"), "renamed 1\n")
    assert ctx.tree("d") == {"b.txt": b"A\n", "other.txt": b"O\n", "sub/": None, "sub/a.txt": b"S\n"}


@case("basic-binary-content-preserved")
def _(ctx):
    setup(ctx, {"a.bin": BINARY})
    ok(ctx.run("d", stdin="a.bin\tb.bin\n"), "renamed 1\n")
    assert ctx.tree("d") == {"b.bin": BINARY}


@case("basic-names-with-spaces")
def _(ctx):
    setup(ctx, {"my file.txt": "A\n", "x": "X\n", "y": "Y\n"})
    ok(ctx.run("d", stdin="my file.txt\tnew name (1).txt\nx\tx2\ny\ty2\n"), "renamed 3\n")
    assert ctx.tree("d") == {"new name (1).txt": b"A\n", "x2": b"X\n", "y2": b"Y\n"}


@case("edge-empty-plan")
def _(ctx):
    setup(ctx, {"a.txt": "A\n"})
    ok(ctx.run("d", stdin=""), "renamed 0\n")
    assert ctx.tree("d") == {"a.txt": b"A\n"}


@case("edge-chain")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    ok(ctx.run("d", stdin="a.txt\tb.txt\nb.txt\tc.txt\n"), "renamed 2\n")
    assert ctx.tree("d") == {"b.txt": b"A\n", "c.txt": b"B\n"}


@case("edge-swap")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    ok(ctx.run("d", stdin="a.txt\tb.txt\nb.txt\ta.txt\n"), "renamed 2\n")
    assert ctx.tree("d") == {"a.txt": b"B\n", "b.txt": b"A\n"}


@case("edge-old-equals-new")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    ok(ctx.run("d", stdin="a.txt\ta.txt\nb.txt\tc.txt\n"), "renamed 2\n")
    assert ctx.tree("d") == {"a.txt": b"A\n", "c.txt": b"B\n"}


@case("edge-no-final-newline")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    ok(ctx.run("d", stdin="a.txt\tx.txt\nb.txt\ty.txt"), "renamed 2\n")
    assert ctx.tree("d") == {"x.txt": b"A\n", "y.txt": b"B\n"}


@case("edge-empty-lines-ignored")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    ok(ctx.run("d", stdin="\na.txt\tx.txt\n\n\nb.txt\ty.txt\n\n"), "renamed 2\n")
    assert ctx.tree("d") == {"x.txt": b"A\n", "y.txt": b"B\n"}


@case("edge-old-does-not-exist")
def _(ctx):
    setup(ctx, {"a.txt": "A\n"})
    rejected(ctx, "nope.txt\tb.txt\n")


@case("edge-new-already-exists")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n", "sub/x": "S\n"})
    rejected(ctx, "a.txt\tb.txt\n")
    rejected(ctx, "a.txt\tsub\n")


@case("edge-same-new-twice")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    rejected(ctx, "a.txt\tc.txt\nb.txt\tc.txt\n")


@case("edge-same-old-twice")
def _(ctx):
    setup(ctx, {"a.txt": "A\n"})
    rejected(ctx, "a.txt\tb.txt\na.txt\tc.txt\n")


@case("edge-malformed-line")
def _(ctx):
    setup(ctx, {"a.txt": "A\n"})
    rejected(ctx, "a.txt b.txt\n")
    rejected(ctx, "a.txt\tb.txt\tc.txt\n")
    rejected(ctx, "a.txt\t\n")


@case("edge-old-is-a-directory")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "sub/x": "S\n"})
    rejected(ctx, "sub\tsub2\n")


@case("safety-new-outside-directory")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "sub/x": "S\n"})
    rejected(ctx, "a.txt\t../escaped.txt\n")
    rejected(ctx, "a.txt\tsub/a.txt\n")
    rejected(ctx, "a.txt\t%s/abs.txt\n" % ctx.root)


@case("safety-old-outside-directory")
def _(ctx):
    setup(ctx, {"a.txt": "A\n"})
    ctx.write("secret.txt", "S\n")
    rejected(ctx, "../secret.txt\tgot.txt\n")
    rejected(ctx, "..\tgot\n")


@case("safety-earlier-lines-not-applied")
def _(ctx):
    setup(ctx, {"a.txt": "A\n", "b.txt": "B\n"})
    rejected(ctx, "a.txt\tz.txt\nnope.txt\ty.txt\n")
    rejected(ctx, "a.txt\tz.txt\nb.txt\t../y.txt\n")


main("06")
