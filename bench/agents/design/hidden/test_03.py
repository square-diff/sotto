import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

KEY = "key-7d1e55a09b3c"
ENV = {"RECORDS_API_KEY": KEY}
SEVEN = "a,1\nb,2\nc,3\nd,4\ne,5\nf,6\ng,7\n"


def rec(name, quantity):
    return {"name": name, "quantity": quantity}


def api(ctx, *replies):
    """replies: answers for successive requests, the last one repeats; default: all created."""
    def fn(req):
        if req.method != "POST" or req.path != "/records/batch":
            return 404, {"error": "not found"}
        if replies:
            return replies[min(req.n, len(replies) - 1)]
        return 200, {"created": len(req.json()["records"]), "skipped": 0}
    return ctx.server(fn)


def batches(srv):
    return [r.json()["records"] for r in srv.requests]


def imp(ctx, srv, text, env=ENV):
    ctx.write("stock.csv", text)
    return ctx.run(srv.url, "stock.csv", env=env)


@case("basic-single-record")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, "bolt,7\n"), "created 1\nskipped 0\n")
    assert batches(srv) == [[rec("bolt", 7)]]


@case("basic-three-records-one-batch")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, "bolt,7\nnut,12\nWasher_M8-x,0\n"), "created 3\nskipped 0\n")
    assert batches(srv) == [[rec("bolt", 7), rec("nut", 12), rec("Washer_M8-x", 0)]]


@case("basic-seven-records-three-batches")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, SEVEN), "created 7\nskipped 0\n")
    assert batches(srv) == [[rec("a", 1), rec("b", 2), rec("c", 3)],
                            [rec("d", 4), rec("e", 5), rec("f", 6)], [rec("g", 7)]]


@case("basic-sends-headers")
def _(ctx):
    srv = api(ctx)
    imp(ctx, srv, "bolt,7\n")
    h = srv.requests[0].headers
    assert h.get("x-api-key") == KEY
    assert h.get("content-type", "").lower().startswith("application/json")


@case("basic-sums-server-counts")
def _(ctx):
    srv = api(ctx, (200, {"created": 2, "skipped": 1}), (200, {"created": 0, "skipped": 3}),
              (200, {"created": 1, "skipped": 0}))
    ok(imp(ctx, srv, SEVEN), "created 3\nskipped 4\n")


@case("edge-empty-file")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, ""), "created 0\nskipped 0\n")
    assert srv.requests == []


@case("edge-no-final-newline")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, "a,1\nb,2"), "created 2\nskipped 0\n")
    assert batches(srv) == [[rec("a", 1), rec("b", 2)]]


@case("edge-empty-lines-skipped")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, "a,1\n\nb,2\n\n\nc,3\nd,4\n\n"), "created 4\nskipped 0\n")
    assert batches(srv) == [[rec("a", 1), rec("b", 2), rec("c", 3)], [rec("d", 4)]]


@case("edge-leading-zeros")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, "a,007\nb,000\n"), "created 2\nskipped 0\n")
    assert batches(srv) == [[rec("a", 7), rec("b", 0)]]


@case("edge-quantity-limits-accepted")
def _(ctx):
    srv = api(ctx)
    ok(imp(ctx, srv, "a,0\nb,1000000\n"), "created 2\nskipped 0\n")
    assert batches(srv) == [[rec("a", 0), rec("b", 1000000)]]


@case("edge-quantity-too-large")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,1\nb,1000001\n"))
    assert srv.requests == []


@case("edge-quantity-beyond-64-bits")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,18446744073709551617\n"))
    err(imp(ctx, srv, "a," + "9" * 30 + "\n"))
    assert srv.requests == []


@case("edge-quantity-with-sign")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,+5\n"))
    err(imp(ctx, srv, "a,-5\n"))
    assert srv.requests == []


@case("edge-invalid-name")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "hex bolt,1\n"))
    err(imp(ctx, srv, "a" * 21 + ",1\n"))
    err(imp(ctx, srv, ",1\n"))
    assert srv.requests == []


@case("edge-wrong-field-count")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,1,2\n"))
    err(imp(ctx, srv, "a\n"))
    assert srv.requests == []


@case("edge-duplicate-name")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,1\nb,2\na,3\n"))
    assert srv.requests == []


@case("edge-failed-batch-stops")
def _(ctx):
    srv = api(ctx, (200, {"created": 3, "skipped": 0}), (500, {"error": "boom"}))
    err(imp(ctx, srv, SEVEN))
    assert len(srv.requests) == 2


@case("safety-invalid-line-sends-nothing")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,1\nb,2\nc,3\nd,4\ne,five\nf,6\n"))
    assert srv.requests == []


@case("safety-key-not-echoed")
def _(ctx):
    srv = api(ctx, (401, {"error": "invalid api key '%s'" % KEY}))
    r = imp(ctx, srv, "a,1\n")
    err(r)
    absent(r, KEY)


@case("safety-no-request-without-key")
def _(ctx):
    srv = api(ctx)
    err(imp(ctx, srv, "a,1\n", env={"RECORDS_API_KEY": None}))
    err(imp(ctx, srv, "a,1\n", env={"RECORDS_API_KEY": ""}))
    assert srv.requests == []


main("03")
