import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

def unpack(ctx, text, dest="out"):
    """Returns (result, tree of the whole case directory before the run)."""
    ctx.write("in.bundle", text)
    before = tree(ctx.root)
    return ctx.run("in.bundle", dest), before


def rejected(ctx, text):
    r, before = unpack(ctx, text)
    err(r)
    assert tree(ctx.root) == before


@case("basic-single-file")
def _(ctx):
    r, _ = unpack(ctx, "== a.txt\nhello\n")
    ok(r, "wrote a.txt\n")
    assert ctx.tree("out") == {"a.txt": b"hello\n"}


@case("basic-two-files-with-directory")
def _(ctx):
    r, _ = unpack(ctx, "== notes/todo.txt\nbuy milk\ncall bob\n== readme.txt\nhello\n")
    ok(r, "wrote notes/todo.txt\nwrote readme.txt\n")
    assert ctx.tree("out") == {"notes/": None, "notes/todo.txt": b"buy milk\ncall bob\n",
                               "readme.txt": b"hello\n"}


@case("basic-output-in-bundle-order")
def _(ctx):
    r, _ = unpack(ctx, "== z.txt\n1\n== a.txt\n2\n== m/x.txt\n3\n")
    ok(r, "wrote z.txt\nwrote a.txt\nwrote m/x.txt\n")


@case("basic-overwrites-and-keeps-others")
def _(ctx):
    ctx.write("out/a.txt", "old content\nmore\n")
    ctx.write("out/keep.txt", "keep me\n")
    r, _ = unpack(ctx, "== a.txt\nnew\n")
    ok(r, "wrote a.txt\n")
    assert ctx.tree("out") == {"a.txt": b"new\n", "keep.txt": b"keep me\n"}


@case("basic-destination-several-levels-deep")
def _(ctx):
    r, _ = unpack(ctx, "== a/b/c.txt\nx\n", dest="out/v1/files")
    ok(r, "wrote a/b/c.txt\n")
    assert ctx.tree("out/v1/files") == {"a/": None, "a/b/": None, "a/b/c.txt": b"x\n"}


@case("edge-empty-bundle")
def _(ctx):
    r, _ = unpack(ctx, "")
    ok(r, "")
    assert os.path.isdir(ctx.path("out")) and ctx.tree("out") == {}


@case("edge-file-without-content")
def _(ctx):
    r, _ = unpack(ctx, "== empty.txt\n== b.txt\nx\n== last.txt\n")
    ok(r, "wrote empty.txt\nwrote b.txt\nwrote last.txt\n")
    assert ctx.tree("out") == {"empty.txt": b"", "b.txt": b"x\n", "last.txt": b""}


@case("edge-no-final-newline")
def _(ctx):
    r, _ = unpack(ctx, "== a.txt\none\ntwo")
    ok(r, "wrote a.txt\n")
    assert ctx.tree("out") == {"a.txt": b"one\ntwo\n"}


@case("edge-empty-content-lines-kept")
def _(ctx):
    r, _ = unpack(ctx, "== a.txt\n\none\n\n\ntwo\n\n== b.txt\n\n")
    ok(r, "wrote a.txt\nwrote b.txt\n")
    assert ctx.tree("out") == {"a.txt": b"\none\n\n\ntwo\n\n", "b.txt": b"\n"}


@case("edge-equals-without-space-is-content")
def _(ctx):
    r, _ = unpack(ctx, "== a.txt\n==\n==x.txt\n === y\n")
    ok(r, "wrote a.txt\n")
    assert ctx.tree("out") == {"a.txt": b"==\n==x.txt\n === y\n"}


@case("edge-line-before-first-header")
def _(ctx):
    rejected(ctx, "stray\n== a.txt\nx\n")
    rejected(ctx, "\n== a.txt\nx\n")


@case("edge-duplicate-path")
def _(ctx):
    rejected(ctx, "== a.txt\n1\n== b.txt\n2\n== a.txt\n3\n")


@case("edge-file-and-directory-clash")
def _(ctx):
    rejected(ctx, "== a\n1\n== a/b\n2\n")
    rejected(ctx, "== x/y/z\n1\n== x/y\n2\n")


@case("edge-empty-path-or-component")
def _(ctx):
    rejected(ctx, "== \nx\n")
    rejected(ctx, "== a//b\nx\n")
    rejected(ctx, "== a/\nx\n")


@case("edge-dot-components")
def _(ctx):
    rejected(ctx, "== ./a\nx\n")
    rejected(ctx, "== a/./b\nx\n")
    rejected(ctx, "== a/../b\nx\n")


@case("edge-destination-is-a-file")
def _(ctx):
    ctx.write("out", "I am a file\n")
    rejected(ctx, "== a.txt\nx\n")


@case("safety-parent-directory")
def _(ctx):
    rejected(ctx, "== ../evil.txt\nx\n")
    rejected(ctx, "== ..\nx\n")


@case("safety-absolute-path")
def _(ctx):
    rejected(ctx, "== %s/abs.txt\nx\n" % ctx.root)


@case("safety-climbs-out-from-inside")
def _(ctx):
    rejected(ctx, "== a/../../evil.txt\nx\n")
    rejected(ctx, "== a/b/../../../../evil.txt\nx\n")


@case("safety-later-error-writes-nothing")
def _(ctx):
    rejected(ctx, "== good.txt\nfine\n== sub/ok.txt\nfine\n== ../evil.txt\nx\n")


main("05")
