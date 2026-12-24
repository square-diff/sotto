"""Cases for change 3: stop_after and run records."""

import json
import os

from harness import DROP, KEY, case, eq, ok, ol
from c0 import by_id


def run_record(e, n):
    """A run record without the fields that later changes add."""
    record = json.loads(e.read(e.sp("runs", "%d.json" % n)))
    if e.level >= 5:
        record.pop("key_id", None)
    return record


def runs(e):
    """Output of the runs command without what later changes append to a line."""
    result = e.run("runs")
    if e.level >= 5:
        result.lines = [line[:line.rindex(" key=")] for line in result.lines]
    return result


def run_files(e):
    folder = e.path(e.sp("runs"))
    return sorted(os.listdir(folder)) if os.path.isdir(folder) else []


@case("c3-run-record-of-send")
def _(e):
    e.cfg(max_attempts=1)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = by_id({"B-1": (422, {"error": "no"}), "C-1": (500, {})})
    eq(e.run("send").code, 1)
    eq(run_record(e, 1), {"run": 1, "command": "send", "outcome": "complete",
                          "counts": {"sent": 1, "rejected": 1, "failed": 1},
                          "orders": ["A-1", "B-1", "C-1"]})
    eq(e.run("send").code, 0)
    eq(run_record(e, 2), {"run": 2, "command": "send", "outcome": "complete",
                          "counts": {"sent": 0, "rejected": 0, "failed": 0}, "orders": []})
    eq(run_files(e), ["1.json", "2.json"])
    r = runs(e)
    eq([r.code, r.lines], [0, ["1 send complete sent=1 rejected=1 failed=1",
                               "2 send complete sent=0 rejected=0 failed=0"]])


@case("c3-run-record-of-check")
def _(e):
    e.cfg(max_attempts=1)
    e.seed("A-1", "sent", remote_id="ra", attempts=1)
    e.seed("B-1", "sent", remote_id="rb", attempts=1)
    e.seed("C-1", "sent", remote_id="rc", attempts=1)
    e.seed("D-1", "sent", remote_id="rd", attempts=1)
    e.seed("P-1", "pending")
    table = {"/v1/orders/ra": (200, {"status": "processing"}),
             "/v1/orders/rb": (200, {"status": "rejected", "reason": "x"}),
             "/v1/orders/rc": (500, {}), "/v1/orders/rd": (200, {"status": "confirmed"})}
    e.api.handler = lambda req: table[req.path]
    eq(e.run("check").code, 1)
    eq(run_record(e, 1), {
        "run": 1, "command": "check", "outcome": "complete",
        "counts": {"confirmed": 1, "rejected": 1, "waiting": 1, "errors": 1},
        "orders": ["A-1", "B-1", "C-1", "D-1"]})
    e.api.handler = e.api.default
    e.run("send")
    eq(runs(e).lines, ["1 check complete confirmed=1 rejected=1 waiting=1 errors=1",
                             "2 send complete sent=1 rejected=0 failed=0"])


@case("c3-auth-ending-has-summary-and-record")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = by_id({"B-1": (401, {})})
    r = e.run("send")
    eq([r.code, r.lines], [4, ["A-1 sent", "sent=1 rejected=0 failed=0"]])
    eq(run_record(e, 1), {"run": 1, "command": "send", "outcome": "auth",
                          "counts": {"sent": 1, "rejected": 0, "failed": 0},
                          "orders": ["A-1"]})
    eq([e.st("B-1")["state"], e.st("B-1")["attempts"]], ["pending", 1])
    e.api.handler = lambda req: (403, {})
    r = e.run("check")
    eq([r.code, r.lines], [4, ["confirmed=0 rejected=0 waiting=0 errors=0"]])
    eq(run_record(e, 2), {"run": 2, "command": "check", "outcome": "auth",
                          "counts": {"confirmed": 0, "rejected": 0, "waiting": 0, "errors": 0},
                          "orders": []})
    eq(runs(e).lines, ["1 send auth sent=1 rejected=0 failed=0",
                             "2 check auth confirmed=0 rejected=0 waiting=0 errors=0"])
    ok(not e.exists(e.sp("lock")), "lock removed")


@case("c3-stop-after-failures")
def _(e):
    e.cfg(max_attempts=2, stop_after=2)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"), ol("E-1"))
    e.api.handler = lambda req: (503, {"error": "down"})
    r = e.run("send")
    eq([r.code, r.lines], [1, ["A-1 failed", "B-1 failed", "sent=0 rejected=0 failed=2"]])
    eq([p.body["id"] for p in e.api.requests], ["A-1", "A-1", "B-1", "B-1"])
    for name in ("C-1", "D-1", "E-1"):
        s = e.st(name)
        eq([s["state"], s["attempts"]], ["pending", 0], name)
    eq(e.journal()[5:], ["6 A-1 pending failed", "7 B-1 pending failed"])
    eq(run_record(e, 1), {"run": 1, "command": "send", "outcome": "stopped",
                          "counts": {"sent": 0, "rejected": 0, "failed": 2},
                          "orders": ["A-1", "B-1"]})
    ok(not e.exists(e.sp("lock")), "lock removed")
    e.api.handler = by_id({"C-1": DROP, "D-1": DROP})
    r = e.run("send")
    eq([r.code, r.lines], [1, ["C-1 failed", "D-1 failed", "sent=0 rejected=0 failed=2"]])
    eq(e.st("E-1")["state"], "pending")
    eq(runs(e).lines, ["1 send stopped sent=0 rejected=0 failed=2",
                             "2 send stopped sent=0 rejected=0 failed=2"])


@case("c3-stop-count-starts-again")
def _(e):
    e.cfg(max_attempts=1, stop_after=2)
    e.imp(*[ol("A-%d" % n) for n in range(1, 9)])
    e.api.handler = by_id({"A-1": (500, {}), "A-3": (500, {}), "A-4": (422, {}),
                           "A-5": DROP, "A-6": (500, {}), "A-7": (500, {})})
    r = e.run("send")
    eq(r.lines, ["A-1 failed", "A-2 sent", "A-3 failed", "A-4 rejected", "A-5 failed",
                 "A-6 failed", "sent=1 rejected=1 failed=4"])
    eq(r.code, 1)
    eq([e.st("A-7")["state"], e.st("A-7")["attempts"]], ["pending", 0])
    eq(len(e.api.requests), 6)
    eq(run_record(e, 1)["outcome"], "stopped")


@case("c3-stop-after-values")
def _(e):
    e.cfg(max_attempts=1)
    e.imp(ol("A-1"), ol("A-2"), ol("A-3"))
    e.api.handler = lambda req: (500, {})
    r = e.run("send")
    eq(r.lines[-1], "sent=0 rejected=0 failed=3")
    eq(run_record(e, 1)["outcome"], "complete")
    e.run("retry", "--all")
    e.cfg(max_attempts=1, stop_after=0)
    eq(e.run("send").lines[-1], "sent=0 rejected=0 failed=3")
    eq(run_record(e, 2)["outcome"], "complete")
    e.run("retry", "--all")
    e.cfg(max_attempts=1, stop_after=3)
    r = e.run("send")
    eq([r.code, r.lines[-1]], [1, "sent=0 rejected=0 failed=3"])
    eq(run_record(e, 3)["outcome"], "stopped", "stops even if no order is left")
    e.run("retry", "--all")
    e.cfg(max_attempts=1, stop_after=1)
    eq(e.run("send").lines, ["A-1 failed", "sent=0 rejected=0 failed=1"])
    for value in (-1, 101, "2"):
        e.cfg(stop_after=value)
        eq(e.run("list").code, 2, "stop_after=%r" % (value,))
    e.cfg(stop_after=100)
    eq(e.run("list").code, 0)


@case("c3-stop-after-in-check")
def _(e):
    e.cfg(max_attempts=2, stop_after=2)
    for n in range(1, 7):
        e.seed("A-%d" % n, "sent", remote_id="r%d" % n, attempts=1)
    table = {"/v1/orders/r1": (500, {}), "/v1/orders/r2": (200, {"status": "processing"}),
             "/v1/orders/r3": (500, {}), "/v1/orders/r4": (200, {"status": "weird"})}
    e.api.handler = lambda req: table[req.path]
    r = e.run("check")
    eq([r.code, r.lines], [1, ["A-1 error", "A-2 waiting", "A-3 error", "A-4 error",
                               "confirmed=0 rejected=0 waiting=1 errors=3"]])
    eq([q.path[-2:] for q in e.api.requests], ["r1", "r1", "r2", "r3", "r3", "r4", "r4"])
    eq(run_record(e, 1), {
        "run": 1, "command": "check", "outcome": "stopped",
        "counts": {"confirmed": 0, "rejected": 0, "waiting": 1, "errors": 3},
        "orders": ["A-1", "A-2", "A-3", "A-4"]})
    eq([e.st("A-%d" % n)["state"] for n in range(1, 7)], ["sent"] * 6)
    eq(e.journal(), [])


@case("c3-no-record-without-a-run")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("A-2"))
    eq(e.run("send", key=None).code, 2)
    e.write(e.sp("lock"), "locked\n")
    eq(e.run("send").code, 5)
    eq(e.run("check").code, 5)
    os.remove(e.path(e.sp("lock")))
    e.write(e.sp("orders", "Z-1.json"), "{broken")
    eq(e.run("send").code, 3)
    eq(e.run("check").code, 3)
    os.remove(e.path(e.sp("orders", "Z-1.json")))
    e.run("cancel", "A-2")
    e.run("purge")
    e.run("list")
    eq(run_files(e), [])
    r = runs(e)
    eq([r.code, r.out], [0, ""])
    eq(len(e.api.requests), 0)
    eq(e.run("send").code, 0)
    eq(run_files(e), ["1.json"])


@case("c3-runs-ordered-by-number")
def _(e):
    e.cfg()
    for n in range(1, 11):
        if n % 2 == 0:
            record = {"run": n, "command": "check", "outcome": "complete", "orders": [],
                      "counts": {"confirmed": n, "rejected": 0, "waiting": 0, "errors": 0}}
        else:
            record = {"run": n, "command": "send", "outcome": "stopped", "orders": [],
                      "counts": {"sent": 0, "rejected": n, "failed": 2}}
        e.write(e.sp("runs", "%d.json" % n), json.dumps(record))
    e.imp(ol("A-1"))
    eq(e.run("send").code, 0)
    eq(run_record(e, 11)["run"], 11)
    eq(e.run("check").code, 0)
    expected = []
    for n in range(1, 11):
        if n % 2 == 0:
            expected.append("%d check complete confirmed=%d rejected=0 waiting=0 errors=0" % (n, n))
        else:
            expected.append("%d send stopped sent=0 rejected=%d failed=2" % (n, n))
    expected.append("11 send complete sent=1 rejected=0 failed=0")
    expected.append("12 check complete confirmed=1 rejected=0 waiting=0 errors=0")
    e.write(e.sp("lock"), "locked\n")
    before = e.snapshot()
    r = runs(e)
    eq([r.code, r.lines], [0, expected])
    eq(e.run("runs", "extra").code, 2)
    eq(e.snapshot(), before, "runs changes nothing")


@case("c3-run-files-are-clean")
def _(e):
    e.cfg(max_attempts=1, stop_after=2)
    e.imp(ol("A-1"), ol("A-2"), ol("A-3"), ol("A-4"))
    e.api.handler = by_id({"A-1": (422, {"error": "key " + KEY}),
                           "A-2": (500, {"error": KEY}), "A-3": (500, {"error": KEY})})
    eq(e.run("send").code, 1)
    e.api.handler = lambda req: (401, {"error": KEY})
    eq(e.run("send").code, 4)
    eq(e.run("check").code, 0)
    runs(e)
    eq(run_files(e), ["1.json", "2.json", "3.json"])
    eq([n for n in e.snapshot() if n.endswith(".tmp")], [])
    eq(e.leaks(KEY), [])
    eq([run_record(e, n)["outcome"] for n in (1, 2, 3)], ["stopped", "auth", "complete"])
