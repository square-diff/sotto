import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

def setup(ctx, files):
    ctx.mkdir("d")
    for name, data in files.items():
        ctx.write("d/" + name, data)


def alive(ctx):
    """Guard for cases that expect no output: the program must at least find a plain pair."""
    ctx.write("guard/a", "g")
    ctx.write("guard/b", "g")
    ok(ctx.run("guard"), "a\nb\n")


@case("basic-one-pair")
def _(ctx):
    setup(ctx, {"a.txt": "same\n", "b.txt": "same\n", "c.txt": "different\n"})
    ok(ctx.run("d"), "a.txt\nb.txt\n")


@case("basic-two-groups")
def _(ctx):
    setup(ctx, {"a.txt": "one\n", "b.txt": "two\n", "c.txt": "one\n", "d.txt": "two\n", "e.txt": "x"})
    ok(ctx.run("d"), "a.txt\nc.txt\n\nb.txt\nd.txt\n")


@case("basic-subdirectories")
def _(ctx):
    setup(ctx, {"a.txt": "1\n", "sub/deep/er/a.txt": "1\n", "sub/b.txt": "2\n"})
    ok(ctx.run("d"), "a.txt\nsub/deep/er/a.txt\n")


@case("basic-no-duplicates")
def _(ctx):
    setup(ctx, {"a.txt": "1\n", "b.txt": "2\n", "sub/c.txt": "3\n"})
    before = ctx.tree("d")
    ok(ctx.run("d"), "")
    alive(ctx)
    assert ctx.tree("d") == before


@case("basic-three-in-a-group")
def _(ctx):
    setup(ctx, {"a": "v", "m/b": "v", "z": "v", "q": "w"})
    ok(ctx.run("d"), "a\nm/b\nz\n")


@case("basic-delete-removes-copies")
def _(ctx):
    setup(ctx, {"a.txt": "same\n", "b.txt": "same\n", "c.txt": "different\n"})
    ok(ctx.run("d", "--delete"), "removed b.txt\n")
    assert ctx.tree("d") == {"a.txt": b"same\n", "c.txt": b"different\n"}


@case("edge-listing-removes-nothing")
def _(ctx):
    setup(ctx, {"a.txt": "same\n", "sub/b.txt": "same\n"})
    before = ctx.tree("d")
    ok(ctx.run("d"), "a.txt\nsub/b.txt\n")
    assert ctx.tree("d") == before


@case("edge-empty-files-are-duplicates")
def _(ctx):
    setup(ctx, {"e1": "", "sub/e2": "", "x": "data"})
    ok(ctx.run("d"), "e1\nsub/e2\n")


@case("edge-uppercase-before-lowercase")
def _(ctx):
    setup(ctx, {"alpha": "s", "Zeta": "s", "beta": "s", "_x": "s"})
    ok(ctx.run("d"), "Zeta\n_x\nalpha\nbeta\n")


@case("edge-whole-path-compared")
def _(ctx):
    setup(ctx, {"a.b": "s", "a/x": "s", "a0": "s"})
    ok(ctx.run("d"), "a.b\na/x\na0\n")


@case("edge-groups-ordered-by-first-path")
def _(ctx):
    setup(ctx, {"m1": "A", "z9": "A", "b/c": "B", "k": "B", "Q": "C", "y": "C"})
    ok(ctx.run("d"), "Q\ny\n\nb/c\nk\n\nm1\nz9\n")


@case("edge-binary-content")
def _(ctx):
    setup(ctx, {"p1": b"\x00\xff\x01\x00", "p2": b"\x00\xff\x01\x00", "q1": b"\xff", "q2": b"\xfe",
                "r1": b"a\r\n", "r2": b"a\n", "s1": b"a\x00", "s2": b"a"})
    ok(ctx.run("d"), "p1\np2\n")


@case("edge-same-size-different-content")
def _(ctx):
    setup(ctx, {"a": "abcd", "b": "abce", "c": "xbcd"})
    ok(ctx.run("d"), "")
    alive(ctx)


@case("edge-empty-directory")
def _(ctx):
    setup(ctx, {})
    ctx.mkdir("d/sub/sub")
    ok(ctx.run("d"), "")
    alive(ctx)


@case("edge-delete-without-duplicates")
def _(ctx):
    setup(ctx, {"a": "1", "sub/b": "2"})
    before = ctx.tree("d")
    ok(ctx.run("d", "--delete"), "")
    alive(ctx)
    assert ctx.tree("d") == before


@case("edge-delete-keeps-emptied-directory")
def _(ctx):
    setup(ctx, {"a": "x", "sub/b": "x"})
    ok(ctx.run("d", "--delete"), "removed sub/b\n")
    assert ctx.tree("d") == {"a": b"x", "sub/": None}


@case("edge-delete-keeps-first-path")
def _(ctx):
    setup(ctx, {"k/one": "v", "m": "v", "z": "v", "other": "w"})
    ok(ctx.run("d", "--delete"), "removed m\nremoved z\n")
    assert ctx.tree("d") == {"k/": None, "k/one": b"v", "other": b"w"}


@case("edge-delete-two-groups")
def _(ctx):
    setup(ctx, {"a.txt": "one\n", "b.txt": "two\n", "c.txt": "one\n", "d.txt": "two\n"})
    ok(ctx.run("d", "--delete"), "removed c.txt\nremoved d.txt\n")
    assert ctx.tree("d") == {"a.txt": b"one\n", "b.txt": b"two\n"}


@case("edge-not-a-directory")
def _(ctx):
    ctx.write("file.txt", "x")
    err(ctx.run("missing"))
    err(ctx.run("file.txt"))


@case("edge-unknown-option")
def _(ctx):
    setup(ctx, {"a": "x", "b": "x"})
    before = ctx.tree("d")
    err(ctx.run("d", "--remove"))
    err(ctx.run("d", "--delete", "extra"))
    err(ctx.run())
    assert ctx.tree("d") == before


main("07")
