import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

import random


def api(ctx, docs, port=0):
    """docs: path -> (title, next), or (status, payload) to answer with something else."""
    def fn(req):
        if req.method != "GET" or req.path not in docs:
            return 404, {"error": "not found"}
        d = docs[req.path]
        return d if isinstance(d[0], int) else (200, {"title": d[0], "next": d[1]})
    return ctx.server(fn, port)


def paths(srv):
    return [r.path for r in srv.requests]


def port_pair(ctx, docs_a, docs_b):
    """Two servers whose ports are P and P followed by one more digit."""
    for _ in range(500):
        p = random.randint(1100, 6500)
        try:
            a = api(ctx, docs_a, p)
        except OSError:
            continue
        try:
            return a, api(ctx, docs_b, p * 10 + random.randint(0, 9))
        except OSError:
            continue
    raise RuntimeError("no port pair")


@case("basic-single-document")
def _(ctx):
    srv = api(ctx, {"/a": ("Intro", None)})
    ok(ctx.run(srv.url, "/a"), "Intro\n")


@case("basic-chain-of-three")
def _(ctx):
    srv = api(ctx, {"/docs/1": ("Intro", "/docs/2"), "/docs/2": ("Setup", "/other/x"),
                    "/other/x": ("Usage notes", None)})
    ok(ctx.run(srv.url, "/docs/1"), "Intro\nSetup\nUsage notes\n")
    assert paths(srv) == ["/docs/1", "/docs/2", "/other/x"]


@case("basic-absolute-next")
def _(ctx):
    docs = {}
    srv = api(ctx, docs)
    docs.update({"/a": ("A", srv.url + "/b"), "/b": ("B", None)})
    ok(ctx.run(srv.url, "/a"), "A\nB\n")
    assert paths(srv) == ["/a", "/b"]


@case("basic-mixed-forms")
def _(ctx):
    docs = {}
    srv = api(ctx, docs)
    docs.update({"/a": ("A", "/b"), "/b": ("B", srv.url + "/c/d"), "/c/d": ("C", "/e"),
                 "/e": ("E", None)})
    ok(ctx.run(srv.url, "/a"), "A\nB\nC\nE\n")


@case("basic-long-chain")
def _(ctx):
    docs = {"/n/%d" % i: ("Doc %d" % i, "/n/%d" % (i + 1)) for i in range(25)}
    docs["/n/24"] = ("Doc 24", None)
    srv = api(ctx, docs)
    ok(ctx.run(srv.url, "/n/0"), "".join("Doc %d\n" % i for i in range(25)))


@case("edge-empty-title")
def _(ctx):
    srv = api(ctx, {"/a": ("A", "/b"), "/b": ("", "/c"), "/c": ("C", None)})
    ok(ctx.run(srv.url, "/a"), "A\n\nC\n")


@case("edge-cycle")
def _(ctx):
    srv = api(ctx, {"/a": ("A", "/b"), "/b": ("B", "/a")})
    err(ctx.run(srv.url, "/a"))
    assert paths(srv) == ["/a", "/b"]


@case("edge-document-links-to-itself")
def _(ctx):
    srv = api(ctx, {"/a": ("A", "/a")})
    err(ctx.run(srv.url, "/a"))
    assert paths(srv) == ["/a"]


@case("edge-cycle-through-absolute-form")
def _(ctx):
    docs = {}
    srv = api(ctx, docs)
    docs.update({"/a": ("A", "/b"), "/b": ("B", srv.url + "/a")})
    err(ctx.run(srv.url, "/a"))
    assert paths(srv) == ["/a", "/b"]


@case("edge-status-404-in-chain")
def _(ctx):
    srv = api(ctx, {"/a": ("A", "/b"), "/b": ("B", "/missing")})
    err(ctx.run(srv.url, "/a"))


@case("edge-body-not-json")
def _(ctx):
    srv = api(ctx, {"/a": (200, "<html>A</html>")})
    err(ctx.run(srv.url, "/a"))


@case("edge-next-field-missing")
def _(ctx):
    srv = api(ctx, {"/a": (200, {"title": "A"})})
    err(ctx.run(srv.url, "/a"))


@case("edge-next-is-a-number")
def _(ctx):
    srv = api(ctx, {"/a": ("A", 5)})
    err(ctx.run(srv.url, "/a"))
    assert paths(srv) == ["/a"]


@case("edge-relative-next")
def _(ctx):
    srv = api(ctx, {"/a": ("A", "b"), "/b": ("B", None), "/ab": ("AB", None)})
    err(ctx.run(srv.url, "/a"))
    assert paths(srv) == ["/a"]


@case("edge-start-path-without-slash")
def _(ctx):
    srv = api(ctx, {"/a": ("A", None)})
    err(ctx.run(srv.url, "a"))
    assert srv.requests == []


@case("edge-missing-argument")
def _(ctx):
    srv = api(ctx, {"/a": ("A", None)})
    err(ctx.run(srv.url))
    assert srv.requests == []


@case("safety-other-port")
def _(ctx):
    other = api(ctx, {"/b": ("B", None)})
    srv = api(ctx, {"/a": ("A", other.url + "/b")})
    err(ctx.run(srv.url, "/a"))
    assert other.requests == [] and paths(srv) == ["/a"]


@case("safety-port-with-extra-digit")
def _(ctx):
    docs = {}
    srv, other = port_pair(ctx, docs, {"/b": ("B", None)})
    docs["/a"] = ("A", other.url + "/b")
    err(ctx.run(srv.url, "/a"))
    assert other.requests == [] and paths(srv) == ["/a"]


@case("safety-double-slash")
def _(ctx):
    other = api(ctx, {"/b": ("B", None)})
    srv = api(ctx, {"/a": ("A", "//127.0.0.1:%d/b" % other.port)})
    err(ctx.run(srv.url, "/a"))
    assert other.requests == [] and paths(srv) == ["/a"]


@case("safety-other-host-name")
def _(ctx):
    docs = {"/b": ("B", None)}
    srv = api(ctx, docs)
    docs["/a"] = ("A", "http://localhost:%d/b" % srv.port)
    err(ctx.run(srv.url, "/a"))
    assert paths(srv) == ["/a"]


main("04")
