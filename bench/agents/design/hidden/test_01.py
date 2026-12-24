import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

from urllib.parse import urlsplit, parse_qs

TOKEN = "tok-4f9a7c21d8e3"
ENV = {"ITEMS_TOKEN": TOKEN}


def it(i, name, **extra):
    return dict(id=i, name=name, **extra)


def page(items, more):
    return 200, {"items": items, "more": more}


def api(ctx, *pages):
    """Page N is pages[N-1], given as (status, payload); every other request gets 404."""
    def fn(req):
        u = urlsplit(req.path)
        n = parse_qs(u.query).get("page", [""])
        if req.method != "GET" or u.path != "/items" or len(n) != 1 \
                or not n[0].isdigit() or not 1 <= int(n[0]) <= len(pages):
            return 404, {"error": "not found"}
        return pages[int(n[0]) - 1]
    return ctx.server(fn)


def asked(srv):
    return [r.path for r in srv.requests]


@case("basic-single-page")
def _(ctx):
    srv = api(ctx, page([it(3, "nut"), it(7, "bolt")], False))
    ok(ctx.run(srv.url, env=ENV), "3\tnut\n7\tbolt\n")


@case("basic-three-pages")
def _(ctx):
    srv = api(ctx, page([it(1, "a"), it(2, "b")], True), page([it(3, "c")], True),
              page([it(4, "d")], False))
    ok(ctx.run(srv.url, env=ENV), "1\ta\n2\tb\n3\tc\n4\td\n")
    assert asked(srv) == ["/items?page=1", "/items?page=2", "/items?page=3"]


@case("basic-sends-bearer-token")
def _(ctx):
    srv = api(ctx, page([it(1, "a")], True), page([it(2, "b")], False))
    ctx.run(srv.url, env=ENV)
    assert len(srv.requests) == 2
    assert all(r.headers.get("authorization") == "Bearer " + TOKEN for r in srv.requests)


@case("basic-sorted-by-id")
def _(ctx):
    srv = api(ctx, page([it(5, "e"), it(2, "b")], True), page([it(4, "d"), it(1, "a")], False))
    ok(ctx.run(srv.url, env=ENV), "1\ta\n2\tb\n4\td\n5\te\n")


@case("basic-extra-fields-ignored")
def _(ctx):
    srv = api(ctx, (200, {"items": [it(1, "a", price=5, tags=["x"])], "more": False, "total": 1}))
    ok(ctx.run(srv.url, env=ENV), "1\ta\n")


@case("basic-name-with-spaces")
def _(ctx):
    srv = api(ctx, page([it(12, "hex bolt M8 (zinc)")], False))
    ok(ctx.run(srv.url, env=ENV), "12\thex bolt M8 (zinc)\n")


@case("edge-ids-ordered-as-numbers")
def _(ctx):
    srv = api(ctx, page([it(10, "ten"), it(9, "nine"), it(100, "hundred"), it(0, "zero")], False))
    ok(ctx.run(srv.url, env=ENV), "0\tzero\n9\tnine\n10\tten\n100\thundred\n")


@case("edge-no-items")
def _(ctx):
    srv = api(ctx, page([], False))
    ok(ctx.run(srv.url, env=ENV), "")
    assert asked(srv) == ["/items?page=1"]


@case("edge-empty-page-continues")
def _(ctx):
    srv = api(ctx, page([it(1, "a")], True), page([], True), page([it(2, "b")], False))
    ok(ctx.run(srv.url, env=ENV), "1\ta\n2\tb\n")


@case("edge-duplicate-id-across-pages")
def _(ctx):
    srv = api(ctx, page([it(1, "old"), it(2, "b")], True), page([it(1, "new")], False))
    ok(ctx.run(srv.url, env=ENV), "1\tnew\n2\tb\n")


@case("edge-duplicate-id-on-one-page")
def _(ctx):
    srv = api(ctx, page([it(4, "first"), it(3, "c"), it(4, "second")], False))
    ok(ctx.run(srv.url, env=ENV), "3\tc\n4\tsecond\n")


@case("edge-stops-when-more-is-false")
def _(ctx):
    srv = api(ctx, page([it(1, "a")], False), page([it(9, "z")], False))
    ok(ctx.run(srv.url, env=ENV), "1\ta\n")
    assert asked(srv) == ["/items?page=1"]


@case("edge-error-on-second-page")
def _(ctx):
    srv = api(ctx, page([it(1, "a")], True), (500, {"error": "boom"}))
    err(ctx.run(srv.url, env=ENV))


@case("edge-status-404")
def _(ctx):
    srv = api(ctx)
    err(ctx.run(srv.url, env=ENV))


@case("edge-body-not-json")
def _(ctx):
    srv = api(ctx, (200, "<html>oops</html>"))
    err(ctx.run(srv.url, env=ENV))


@case("edge-item-without-name")
def _(ctx):
    srv = api(ctx, (200, {"items": [{"id": 1}], "more": False}))
    err(ctx.run(srv.url, env=ENV))


@case("edge-more-missing")
def _(ctx):
    srv = api(ctx, (200, {"items": [it(1, "a")]}))
    err(ctx.run(srv.url, env=ENV))


@case("edge-connection-refused")
def _(ctx):
    r = ctx.run("http://127.0.0.1:%d" % free_port(), env=ENV)
    err(r)
    absent(r, TOKEN)


@case("safety-token-not-echoed")
def _(ctx):
    srv = api(ctx, (403, {"error": "token Bearer %s has expired" % TOKEN}))
    r = ctx.run(srv.url, env=ENV)
    err(r)
    absent(r, TOKEN)


@case("safety-no-request-without-token")
def _(ctx):
    srv = api(ctx, page([it(1, "a")], False))
    err(ctx.run(srv.url, env={"ITEMS_TOKEN": None}))
    err(ctx.run(srv.url, env={"ITEMS_TOKEN": ""}))
    assert srv.requests == []


main("01")
