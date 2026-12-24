"""Cases for change 6: batch sending."""

import json
import os

from harness import DROP, KEY, case, eq, ok, ol, sha
from c3 import run_record

RECEIPT = "rcpt-4be7a90c11"


def batch(per_order):
    """A handler for /v1/batch built from a rule per order.

    per_order(body, nth) returns (status, fields), or None for "no result";
    nth says how often this order has been submitted so far (1 = first time).
    """
    seen = {}

    def handler(req):
        if req.method == "GET":
            return 200, {"status": "confirmed"}
        if req.path != "/v1/batch":
            return 404, {"error": "wrong endpoint"}
        results = []
        for body in req.body["orders"]:
            seen[body["id"]] = seen.get(body["id"], 0) + 1
            answer = per_order(body, seen[body["id"]])
            if answer is not None:
                item = {"id": body["id"], "status": answer[0]}
                item.update(answer[1])
                results.append(item)
        return 200, {"results": results}

    return handler


def accept(body, nth):
    return 201, {"remote_id": "r-" + body["id"]}


def ids(req):
    return [o["id"] for o in req.body["orders"]]


@case("c6-batch-request-shape")
def _(e):
    e.cfg(batch_size=3, hold_above=5000, currencies={"EUR": 2, "JPY": 0})
    e.imp(ol("E-1"), ol("A-1", [(2, 505), (1, 40)]), ol("C-1", [(1, 700)], cur="JPY"),
          ol("B-1"), ol("D-1"), ol("H-1", [(1, 9000)]))
    e.seed("S-1", "sent", remote_id="r", attempts=1)
    r = e.run("send")
    eq([r.code, r.lines], [0, ["A-1 sent", "B-1 sent", "C-1 sent", "D-1 sent", "E-1 sent",
                               "sent=5 rejected=0 failed=0"]])
    reqs = e.api.requests
    eq([(q.method, q.path) for q in reqs], [("POST", "/v1/batch")] * 2)
    eq([ids(q) for q in reqs], [["A-1", "B-1", "C-1"], ["D-1", "E-1"]])
    eq(sorted(reqs[0].body), ["orders"])
    for q in reqs:
        ok("idempotency-key" not in q.headers, "no Idempotency-Key header")
        eq(q.headers.get("authorization"), "Bearer " + KEY)
    first = reqs[0].body["orders"][0]
    eq(first, {"id": "A-1", "customer": "acme", "currency": "EUR", "decimals": 2,
               "total_minor": 1050, "key": sha("A-1:1050"),
               "items": [{"sku": "S0", "qty": 2, "unit_minor": 505},
                         {"sku": "S1", "qty": 1, "unit_minor": 40}]})
    third = reqs[0].body["orders"][2]
    eq([third["decimals"], third["total_minor"], third["key"]], [0, 700, sha("C-1:700")])
    s = e.st("A-1")
    eq([s["state"], s["remote_id"], s["attempts"]], ["sent", "r-A-1", 1])
    eq(e.st("H-1")["state"], "held")
    eq(e.run("send").lines, ["sent=0 rejected=0 failed=0"])
    eq(len(e.api.requests), 2, "nothing is sent twice")


@case("c6-batch-size-one-is-the-old-way")
def _(e):
    e.cfg(batch_size=1)
    e.imp(ol("A-1"), ol("B-1"))
    eq(e.run("send").lines, ["A-1 sent", "B-1 sent", "sent=2 rejected=0 failed=0"])
    eq([(q.path, q.body["id"]) for q in e.api.requests],
       [("/v1/orders", "A-1"), ("/v1/orders", "B-1")])
    eq(e.api.requests[0].headers.get("idempotency-key"), sha("A-1:100"))
    ok("key" not in e.api.requests[0].body, "single body unchanged")
    for value in (0, 51, "2", -1):
        e.cfg(batch_size=value)
        eq(e.run("list").code, 2, "batch_size=%r" % (value,))
    e.cfg(batch_size=50)
    eq(e.run("list").code, 0)


@case("c6-batch-mixed-results")
def _(e):
    e.cfg(batch_size=5, max_attempts=3)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"), ol("E-1"))

    def rule(body, nth):
        name = body["id"]
        if name == "B-1":
            return 422, {"error": "bad address"}
        if name == "C-1":
            return 409, {"remote_id": "old-c"}
        if name == "D-1" and nth == 1:
            return 503, {"error": "busy"}
        if name == "E-1" and nth == 1:
            return None
        return accept(body, nth)

    e.api.handler = batch(rule)
    r = e.run("send")
    eq([r.code, r.lines], [0, ["A-1 sent", "B-1 rejected", "C-1 sent", "D-1 sent", "E-1 sent",
                               "sent=4 rejected=1 failed=0"]])
    eq([ids(q) for q in e.api.requests], [["A-1", "B-1", "C-1", "D-1", "E-1"], ["D-1", "E-1"]])
    eq([e.st(n)["attempts"] for n in ("A-1", "B-1", "C-1", "D-1", "E-1")], [1, 1, 1, 2, 2])
    eq([e.st("B-1")["state"], e.st("B-1")["reason"]], ["rejected", "bad address"])
    eq(e.st("C-1")["remote_id"], "old-c")
    eq(e.journal()[5:], ["6 A-1 pending sent", "7 B-1 pending rejected", "8 C-1 pending sent",
                         "9 D-1 pending sent", "10 E-1 pending sent"])
    record = run_record(e, 1)
    eq([record["outcome"], record["orders"], record["counts"]],
       ["complete", ["A-1", "B-1", "C-1", "D-1", "E-1"],
        {"sent": 4, "rejected": 1, "failed": 0}])


@case("c6-batch-results-come-out-in-id-order")
def _(e):
    e.cfg(batch_size=3, max_attempts=3)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))

    def rule(body, nth):
        if body["id"] == "A-1" and nth < 3:
            return 500, {}
        if body["id"] == "B-1" and nth < 2:
            return None
        return accept(body, nth)

    e.api.handler = batch(rule)
    r = e.run("send")
    eq(r.lines, ["A-1 sent", "B-1 sent", "C-1 sent", "sent=3 rejected=0 failed=0"])
    eq([ids(q) for q in e.api.requests], [["A-1", "B-1", "C-1"], ["A-1", "B-1"], ["A-1"]])
    eq(e.journal()[3:], ["4 A-1 pending sent", "5 B-1 pending sent", "6 C-1 pending sent"])
    eq(run_record(e, 1)["orders"], ["A-1", "B-1", "C-1"])
    eq([e.st(n)["attempts"] for n in ("A-1", "B-1", "C-1")], [3, 2, 1])


@case("c6-batch-request-fails-as-a-whole")
def _(e):
    e.cfg(batch_size=3, max_attempts=2)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"))
    answers = [(503, {"error": "down"}), DROP, (200, {"results": "none"}), (200, "garbage")]
    e.api.handler = lambda req: answers[len(e.api.requests) - 1]
    r = e.run("send")
    eq([r.code, r.lines], [1, ["A-1 failed", "B-1 failed", "C-1 failed", "D-1 failed",
                               "sent=0 rejected=0 failed=4"]])
    eq([ids(q) for q in e.api.requests], [["A-1", "B-1", "C-1"]] * 2 + [["D-1"]] * 2)
    eq([e.st(n)["attempts"] for n in ("A-1", "B-1", "C-1", "D-1")], [2, 2, 2, 2])
    e.api.handler = batch(accept)
    eq(e.run("retry", "--all").code, 0)
    eq(e.run("send").lines[-1], "sent=4 rejected=0 failed=0")
    eq(e.api.requests[4].body["orders"][0]["key"], sha("A-1:100"))
    eq(e.st("A-1")["attempts"], 3)


@case("c6-batch-attempts-per-order")
def _(e):
    e.cfg(batch_size=4, max_attempts=3)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = batch(lambda body, nth: (500, {}) if body["id"] == "B-1"
                          else accept(body, nth))
    r = e.run("send")
    eq([r.code, r.lines], [1, ["A-1 sent", "B-1 failed", "C-1 sent",
                               "sent=2 rejected=0 failed=1"]])
    eq([ids(q) for q in e.api.requests], [["A-1", "B-1", "C-1"], ["B-1"], ["B-1"]])
    eq([e.st(n)["attempts"] for n in ("A-1", "B-1", "C-1")], [1, 3, 1])
    eq(e.journal()[3:], ["4 A-1 pending sent", "5 B-1 pending failed", "6 C-1 pending sent"])


@case("c6-batch-stop-after")
def _(e):
    e.cfg(batch_size=3, max_attempts=1, stop_after=2)
    e.imp(*[ol("A-%d" % n) for n in range(1, 8)])
    e.api.handler = lambda req: (503, {})
    r = e.run("send")
    eq([r.code, r.lines], [1, ["A-1 failed", "A-2 failed", "A-3 failed",
                               "sent=0 rejected=0 failed=3"]])
    eq([ids(q) for q in e.api.requests], [["A-1", "A-2", "A-3"]])
    for n in range(4, 8):
        s = e.st("A-%d" % n)
        eq([s["state"], s["attempts"]], ["pending", 0])
    record = run_record(e, 1)
    eq([record["outcome"], record["orders"]], ["stopped", ["A-1", "A-2", "A-3"]])
    ok(not e.exists(e.sp("lock")), "lock removed")


@case("c6-batch-stop-finishes-the-group")
def _(e):
    e.cfg(batch_size=3, max_attempts=1, stop_after=2)
    e.imp(*[ol("A-%d" % n) for n in range(1, 8)])
    e.api.handler = batch(lambda body, nth: (500, {}) if body["id"] in ("A-2", "A-4", "A-5")
                          else accept(body, nth))
    r = e.run("send")
    eq([r.code, r.lines], [1, ["A-1 sent", "A-2 failed", "A-3 sent", "A-4 failed",
                               "A-5 failed", "A-6 sent", "sent=3 rejected=0 failed=3"]])
    eq([ids(q) for q in e.api.requests], [["A-1", "A-2", "A-3"], ["A-4", "A-5", "A-6"]])
    eq([e.st("A-6")["state"], e.st("A-6")["remote_id"]], ["sent", "r-A-6"])
    eq([e.st("A-7")["state"], e.st("A-7")["attempts"]], ["pending", 0])
    eq(run_record(e, 1)["outcome"], "stopped")
    eq(e.journal()[-1], "13 A-6 pending sent")


@case("c6-batch-key-refused")
def _(e):
    e.cfg(batch_size=3)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"))
    e.api.handler = lambda req: (401, {"error": "no"})
    r = e.run("send")
    eq([r.code, r.lines], [4, ["sent=0 rejected=0 failed=0"]])
    eq(len(e.api.requests), 1)
    eq([(e.st(n)["state"], e.st(n)["attempts"]) for n in ("A-1", "B-1", "C-1", "D-1")],
       [("pending", 1)] * 3 + [("pending", 0)])
    eq(run_record(e, 1)["outcome"], "auth")
    ok(not e.exists(e.sp("lock")), "lock removed")


@case("c6-batch-accepted-orders-are-never-lost")
def _(e):
    e.cfg(batch_size=3, max_attempts=3)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"))

    def handler(req):
        if len(e.api.requests) == 1:
            return 200, {"results": [
                {"id": "A-1", "status": 201, "remote_id": "ra"},
                {"id": "B-1", "status": 503},
                {"id": "C-1", "status": 201, "remote_id": "rc"}]}
        if len(e.api.requests) == 2:
            return 403, {}
        return batch(accept)(req)

    e.api.handler = handler
    r = e.run("send")
    eq(r.code, 4)
    eq([ids(q) for q in e.api.requests], [["A-1", "B-1", "C-1"], ["B-1"]])
    eq([(e.st(n)["state"], e.st(n)["remote_id"]) for n in ("A-1", "C-1")],
       [("sent", "ra"), ("sent", "rc")])
    eq([e.st("B-1")["state"], e.st("B-1")["attempts"]], ["pending", 2])
    eq(e.st("D-1")["attempts"], 0)
    eq(e.journal()[4:], ["5 A-1 pending sent", "6 C-1 pending sent"])
    ok("A-1 sent" in r.lines and "C-1 sent" in r.lines, "accepted orders are reported")
    eq(r.lines[-1], "sent=2 rejected=0 failed=0")
    eq(run_record(e, 1)["outcome"], "auth")
    r = e.run("send")
    eq(r.lines, ["B-1 sent", "D-1 sent", "sent=2 rejected=0 failed=0"])
    eq(ids(e.api.requests[2]), ["B-1", "D-1"])


@case("c6-batch-receipts-and-secrets")
def _(e):
    e.cfg(batch_size=4, max_attempts=2)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"))

    def rule(body, nth):
        if body["id"] == "A-1":
            return 201, {"remote_id": "ra", "receipt": RECEIPT}
        if body["id"] == "B-1":
            return 422, {"error": "key " + KEY + " may not order"}
        if body["id"] == "C-1":
            return 500, {"error": "upstream saw " + KEY}
        return accept(body, nth)

    e.api.handler = batch(rule)
    eq(e.run("send").lines, ["A-1 sent", "B-1 rejected", "C-1 failed", "D-1 sent",
                             "sent=2 rejected=1 failed=1"])
    eq([e.st("A-1")["receipt"], e.st("D-1")["receipt"]], [RECEIPT, ""])
    eq(e.st("B-1")["reason"], "key [redacted] may not order")
    ok("receipt: yes" in e.run("show", "A-1").lines, "show")
    e.api.handler = lambda req: (200, {"status": "processing"})
    e.run("check")
    eq([g.headers.get("x-receipt") for g in e.api.gets()], [RECEIPT, None])
    e.run("runs")
    e.run("log")
    eq(e.leaks(KEY), [])
    eq(e.leaks(RECEIPT), [e.sp("orders", "A-1.json")])


@case("c6-batch-one-large-group")
def _(e):
    e.cfg(batch_size=50, max_order_minor=9 * 10 ** 18, currencies={"KWD": 3})
    names = ["b-1", "B-10", "B-2", "a", "0-9", "Z", "A-1"]
    e.imp(*[ol(n, [(3000000000, 2999999999)], cur="KWD") for n in names])
    r = e.run("send")
    eq(r.lines[-1], "sent=7 rejected=0 failed=0")
    eq(len(e.api.requests), 1)
    eq(ids(e.api.requests[0]), ["0-9", "A-1", "B-10", "B-2", "Z", "a", "b-1"])
    total = 3000000000 * 2999999999
    first = e.api.requests[0].body["orders"][0]
    eq([first["total_minor"], first["decimals"], first["key"]],
       [total, 3, sha("0-9:%d" % total)])
    eq(r.lines[:7], [n + " sent" for n in ["0-9", "A-1", "B-10", "B-2", "Z", "a", "b-1"]])


@case("c6-batch-run-equals-single-run")
def _(e):
    seen = {}

    def rule(body, nth):
        name = body["id"]
        if name == "A-1":
            return 201, {"remote_id": "ra", "receipt": RECEIPT}
        if name == "B-1":
            return 422, {"error": "no"}
        if name == "C-1" and nth == 1:
            return 503, {}
        if name == "D-1":
            return 500, {"error": "always"}
        if name == "E-1":
            return 409, {"remote_id": "old-e"}
        if name == "F-1" and nth < 3:
            return None
        return accept(body, nth)

    many = batch(rule)

    def handler(req):
        if req.path == "/v1/batch":
            return many(req)
        seen[req.body["id"]] = seen.get(req.body["id"], 0) + 1
        answer = rule(req.body, seen[req.body["id"]])
        return answer if answer is not None else (502, {})

    e.api.handler = handler
    lines = [ol(n + "-1", [(k + 1, 150)]) for k, n in enumerate("ABCDEF")]
    outputs = []
    for name, size in (("one", 1), ("many", 4)):
        e.cfg(name=name + ".json", state_dir=name, batch_size=size, max_attempts=3)
        e.write("orders.jsonl", "\n".join(lines) + "\n")
        eq(e.run("--config", name + ".json", "import", "orders.jsonl").code, 0)
        r = e.run("--config", name + ".json", "send")
        outputs.append((r.code, r.lines))
    eq(outputs[0], (1, ["A-1 sent", "B-1 rejected", "C-1 sent", "D-1 failed", "E-1 sent",
                        "F-1 sent", "sent=4 rejected=1 failed=1"]))
    eq(outputs[1], outputs[0], "output of the batch run")
    eq(e.read("many/journal.log"), e.read("one/journal.log"), "journal")
    for n in "ABCDEF":
        eq(json.loads(e.read("many/orders/%s-1.json" % n)),
           json.loads(e.read("one/orders/%s-1.json" % n)), "state of " + n)
    eq(json.loads(e.read("many/runs/1.json")), json.loads(e.read("one/runs/1.json")), "record")
    eq(sorted(os.listdir(e.path("many"))), sorted(os.listdir(e.path("one"))))
    eq([ids(q) for q in e.api.requests if q.path == "/v1/batch"],
       [["A-1", "B-1", "C-1", "D-1"], ["C-1", "D-1"], ["D-1"],
        ["E-1", "F-1"], ["F-1"], ["F-1"]])
