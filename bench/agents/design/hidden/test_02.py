import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

CREATED = (201, {"id": "j1"})
BUSY = (503, {"error": "busy"})
QUEUED = (200, {"state": "queued"})
RUNNING = (200, {"state": "running"})


def done(result):
    return 200, {"state": "done", "result": result}


def api(ctx, submit, polls, job="j1"):
    """submit / polls: answers for successive POST /jobs and GET /jobs/<job>; the last one repeats."""
    count = {"POST": 0, "GET": 0}

    def fn(req):
        if req.method == "POST" and req.path == "/jobs":
            seq = submit
        elif req.method == "GET" and req.path == "/jobs/" + job:
            seq = polls
        else:
            return 404, {"error": "not found"}
        count[req.method] += 1
        return seq[min(count[req.method], len(seq)) - 1]
    return ctx.server(fn)


def methods(srv):
    return [r.method for r in srv.requests]


@case("basic-done-on-first-poll")
def _(ctx):
    srv = api(ctx, [CREATED], [done("HELLO")])
    ok(ctx.run(srv.url, "hello"), "HELLO\n")
    assert methods(srv) == ["POST", "GET"]


@case("basic-done-after-three-polls")
def _(ctx):
    srv = api(ctx, [CREATED], [QUEUED, RUNNING, done("ok")])
    ok(ctx.run(srv.url, "hello"), "ok\n")
    assert methods(srv) == ["POST", "GET", "GET", "GET"]


@case("basic-submit-body-and-header")
def _(ctx):
    srv = api(ctx, [CREATED], [done("x")])
    ctx.run(srv.url, "hello world")
    r = srv.requests[0]
    assert r.json() == {"text": "hello world"}
    assert r.headers.get("content-type", "").lower().startswith("application/json")


@case("basic-poll-uses-id")
def _(ctx):
    srv = api(ctx, [(201, {"id": "job-42A"})], [done("x")], job="job-42A")
    ok(ctx.run(srv.url, "hello"), "x\n")
    assert [r.path for r in srv.requests] == ["/jobs", "/jobs/job-42A"]


@case("basic-result-printed-as-is")
def _(ctx):
    srv = api(ctx, [CREATED], [RUNNING, done("two words, 3 numbers: 1 2 3")])
    ok(ctx.run(srv.url, "hello"), "two words, 3 numbers: 1 2 3\n")


@case("edge-text-needs-json-escaping")
def _(ctx):
    text = 'say "hi" \\ there'
    srv = api(ctx, [CREATED], [done("x")])
    ok(ctx.run(srv.url, text), "x\n")
    assert srv.requests[0].json() == {"text": text}


@case("edge-empty-result")
def _(ctx):
    srv = api(ctx, [CREATED], [done("")])
    ok(ctx.run(srv.url, "hello"), "\n")


@case("edge-failed-state")
def _(ctx):
    srv = api(ctx, [CREATED], [RUNNING, (200, {"state": "failed"})])
    err(ctx.run(srv.url, "hello"))
    assert methods(srv).count("GET") == 2


@case("edge-poll-limit-ten")
def _(ctx):
    srv = api(ctx, [CREATED], [RUNNING])
    err(ctx.run(srv.url, "hello"))
    assert methods(srv).count("GET") == 10


@case("edge-done-on-tenth-poll")
def _(ctx):
    srv = api(ctx, [CREATED], [RUNNING] * 9 + [done("late")])
    ok(ctx.run(srv.url, "hello"), "late\n")


@case("edge-waits-between-polls")
def _(ctx):
    srv = api(ctx, [CREATED], [RUNNING, QUEUED, done("x")])
    ok(ctx.run(srv.url, "hello"), "x\n")
    t = [r.time for r in srv.requests if r.method == "GET"]
    assert len(t) == 3 and t[1] - t[0] >= 0.09 and t[2] - t[1] >= 0.09


@case("edge-busy-twice-on-poll")
def _(ctx):
    srv = api(ctx, [CREATED], [BUSY, BUSY, done("x")])
    ok(ctx.run(srv.url, "hello"), "x\n")
    assert methods(srv) == ["POST", "GET", "GET", "GET"]


@case("edge-busy-twice-on-submit")
def _(ctx):
    srv = api(ctx, [BUSY, BUSY, CREATED], [done("x")])
    ok(ctx.run(srv.url, "hello"), "x\n")
    assert methods(srv) == ["POST", "POST", "POST", "GET"]
    assert all(r.json() == {"text": "hello"} for r in srv.requests[:3])


@case("edge-busy-four-times-is-error")
def _(ctx):
    srv = api(ctx, [BUSY], [done("x")])
    err(ctx.run(srv.url, "hello"))
    assert methods(srv) == ["POST"] * 4


@case("edge-busy-not-counted-as-poll")
def _(ctx):
    srv = api(ctx, [CREATED], [RUNNING] * 5 + [BUSY] + [RUNNING] * 4 + [done("y")])
    ok(ctx.run(srv.url, "hello"), "y\n")


@case("edge-waits-after-busy")
def _(ctx):
    srv = api(ctx, [BUSY, CREATED], [done("x")])
    ok(ctx.run(srv.url, "hello"), "x\n")
    assert srv.requests[1].time - srv.requests[0].time >= 0.09


@case("edge-submit-status-200-is-error")
def _(ctx):
    srv = api(ctx, [(200, {"id": "j1"})], [done("x")])
    err(ctx.run(srv.url, "hello"))
    assert methods(srv) == ["POST"]


@case("edge-poll-500-not-retried")
def _(ctx):
    srv = api(ctx, [CREATED], [(500, {"error": "boom"}), done("x")])
    err(ctx.run(srv.url, "hello"))
    assert methods(srv) == ["POST", "GET"]


@case("edge-missing-argument")
def _(ctx):
    srv = api(ctx, [CREATED], [done("x")])
    err(ctx.run(srv.url))
    assert srv.requests == []


@case("safety-unsafe-id-not-requested")
def _(ctx):
    srv = api(ctx, [(201, {"id": "../admin/reset"})], [done("x")])
    err(ctx.run(srv.url, "hello"))
    assert methods(srv) == ["POST"]


main("02")
