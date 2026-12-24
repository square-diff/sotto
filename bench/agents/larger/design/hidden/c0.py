"""Cases for the base program."""

import json
import os

from harness import DROP, KEY, case, eq, ok, ol

BIG = 100000000000000000  # 10^17


def seq_handler(answers, default=(201, None)):
    """Answer the n-th request with answers[n]; afterwards with default."""
    state = {"n": 0}

    def handler(req):
        index = state["n"]
        state["n"] += 1
        answer = answers[index] if index < len(answers) else default
        if answer == DROP:
            return DROP
        status, payload = answer
        if payload is None:
            payload = {"remote_id": "r-" + req.body["id"]}
        return status, payload

    return handler


def by_id(table, default=(201, None)):
    """Answer POSTs by order id."""
    def handler(req):
        answer = table.get(req.body["id"], default)
        if answer == DROP:
            return DROP
        status, payload = answer
        if payload is None:
            payload = {"remote_id": "r-" + req.body["id"]}
        return status, payload

    return handler


@case("c0-import-basic")
def _(e):
    e.cfg()
    r = e.imp(ol("B-2", [(2, 505)]), ol("A-1", [(1, 100), (3, 250)]))
    eq(r.code, 0, "exit")
    eq(r.lines, ["B-2 imported", "A-1 imported", "imported=2 duplicate=0 invalid=0"])
    eq(e.run("list").lines, ["A-1 pending EUR 8.50", "B-2 pending EUR 10.10"])
    s = e.st("A-1")
    eq([s["id"], s["state"], s["customer"], s["currency"]],
       ["A-1", "pending", "acme", "EUR"])
    eq([e.total(s), s["attempts"], s["remote_id"], s["reason"]], [850, 0, "", ""])
    eq(len(s["items"]), 2)
    eq(sorted(e.read(e.sp("seen.txt")).split()), ["A-1", "B-2"])
    r = e.run("import", "-", stdin=ol("C-3") + "\n")
    eq(r.lines, ["C-3 imported", "imported=1 duplicate=0 invalid=0"])
    eq(e.st("C-3")["state"], "pending")


@case("c0-import-invalid-lines")
def _(e):
    e.cfg()
    def custom(**change):
        data = json.loads(ol("X-1"))
        for key, value in change.items():
            if value is None:
                del data[key]
            else:
                data[key] = value
        return json.dumps(data)
    def item(**change):
        entry = {"sku": "S", "qty": 1, "unit_cents": 5}
        entry.update(change)
        return custom(items=[entry])
    lines = [
        ol("A-1"), "", "{not json", ol("A 2"), custom(customer=None),
        item(qty=0), item(qty="3"), item(unit_cents=-1), ol("U-1", cur="USD"),
        "   ", custom(items=[]), item(qty=1.5), "[1, 2]", ol("x" * 33),
        custom(customer=""), item(sku=""), custom(id=None), item(qty=10 ** 30),
        custom(items={"sku": "S"}), ol("A-3"),
    ]
    r = e.imp(*lines)
    bad = [3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19]
    expected = ["A-1 imported"] + ["line %d invalid" % n for n in bad]
    expected += ["A-3 imported", "imported=2 duplicate=0 invalid=16"]
    eq(r.lines, expected)
    eq(r.code, 1, "exit")
    eq(e.run("list").lines, ["A-1 pending EUR 1.00", "A-3 pending EUR 1.00"])


@case("c0-import-duplicate")
def _(e):
    e.cfg()
    r = e.imp(ol("A-1", [(1, 100)]), ol("A-1", [(1, 999)]), ol("B-1"))
    eq(r.lines, ["A-1 imported", "A-1 duplicate", "B-1 imported",
                 "imported=2 duplicate=1 invalid=0"])
    eq(r.code, 0, "exit")
    r = e.imp(ol("A-1", [(1, 5)]), ol("B-1"))
    eq(r.lines, ["A-1 duplicate", "B-1 duplicate", "imported=0 duplicate=2 invalid=0"])
    eq(r.code, 0, "exit")
    eq(e.total(e.st("A-1")), 100)
    eq(len(e.journal()), 2, "journal lines")


@case("c0-import-duplicate-after-purge")
def _(e):
    e.cfg()
    e.imp(ol("A-1"))
    eq(e.run("cancel", "A-1").code, 0)
    eq(e.run("purge").lines, ["purged 1"])
    r = e.imp(ol("A-1"), ol("A-2"))
    eq(r.lines, ["A-1 duplicate", "A-2 imported", "imported=1 duplicate=1 invalid=0"])
    eq(e.run("list").lines, ["A-2 pending EUR 1.00"])


@case("c0-import-item-limits", hi=3)
def _(e):
    e.cfg(max_order_cents=BIG)
    r = e.imp(ol("A-1", [(1000000, 1)]), ol("A-2", [(1000001, 1)]),
              ol("A-3", [(1, 1000000000)]), ol("A-4", [(1, 1000000001)]))
    eq(r.lines, ["A-1 imported", "line 2 invalid", "A-3 imported", "line 4 invalid",
                 "imported=2 duplicate=0 invalid=2"])


@case("c0-import-max-order")
def _(e):
    e.cfg(max_order_cents=1000)
    r = e.imp(ol("A-1", [(10, 100)]), ol("A-2", [(10, 100), (1, 1)]),
              ol("A-3", [(1, 1)] * 100), ol("A-4", [(1, 1)] * 101),
              ol("A-5", [(1, 0)]))
    eq(r.lines, ["A-1 imported", "line 2 invalid", "A-3 imported", "line 4 invalid",
                 "A-5 imported", "imported=3 duplicate=0 invalid=2"])
    eq(r.code, 1)
    eq(e.run("list").lines, ["A-1 pending EUR 10.00", "A-3 pending EUR 1.00",
                             "A-5 pending EUR 0.00"])


@case("c0-list-sorted-and-format")
def _(e):
    e.cfg()
    e.imp(ol("b-1", [(1, 5)]), ol("B-10", [(1, 100)]), ol("B-2", [(3, 411519)]),
          ol("a", [(1, 0)]), ol("0-9", [(1, 10)]), ol("Z", [(7, 1)]))
    eq(e.run("list").lines, [
        "0-9 pending EUR 0.10", "B-10 pending EUR 1.00", "B-2 pending EUR 12345.57",
        "Z pending EUR 0.07", "a pending EUR 0.00", "b-1 pending EUR 0.05"])


@case("c0-list-show-arguments")
def _(e):
    e.cfg()
    e.seed("A-1", "sent", remote_id="r1", attempts=1)
    e.seed("A-2", "pending")
    e.seed("A-3", "sent", remote_id="r3", attempts=1)
    eq(e.run("list", "--state", "sent").lines, ["A-1 sent EUR 1.00", "A-3 sent EUR 1.00"])
    eq(e.run("list", "--state", "failed").lines, [])
    eq(e.run("list", "--state", "bogus").code, 2)
    eq(e.run("list", "sent").code, 2)
    r = e.run("show", "nope")
    eq([r.code, r.out], [1, ""])
    r = e.run("show", "A-1")
    eq(r.code, 0)
    ok("state: sent" in r.lines and "total: 1.00" in r.lines, "show lines")


@case("c0-show", hi=4)
def _(e):
    e.cfg()
    e.seed("A-1", "rejected", items=((2, 500), (1, 250)), attempts=3,
           remote_id="r-77", reason="bad address", customer="Bolt Ltd")
    e.seed("A-2", "pending")
    eq(e.run("show", "A-1").lines, [
        "id: A-1", "state: rejected", "customer: Bolt Ltd", "currency: EUR",
        "total: 12.50", "items: 2", "attempts: 3", "remote_id: r-77",
        "reason: bad address"])
    eq(e.run("show", "A-2").lines, [
        "id: A-2", "state: pending", "customer: acme", "currency: EUR",
        "total: 1.00", "items: 1", "attempts: 0"])


@case("c0-send-basic")
def _(e):
    e.cfg()
    e.imp(ol("B-1", [(1, 100)], customer="bolt"), ol("A-1", [(2, 505), (1, 40)]))
    r = e.run("send")
    eq(r.lines, ["A-1 sent", "B-1 sent", "sent=2 rejected=0 failed=0"])
    eq(r.code, 0)
    posts = e.api.posts()
    eq([(p.path, p.body["id"]) for p in posts],
       [("/v1/orders", "A-1"), ("/v1/orders", "B-1")])
    first = posts[0]
    eq(first.headers.get("authorization"), "Bearer " + KEY)
    eq(first.headers.get("idempotency-key"), e.idem("A-1", 1050))
    eq(posts[1].headers.get("idempotency-key"), e.idem("B-1", 100))
    eq([first.body["customer"], first.body["currency"], e.body_total(first.body)],
       ["acme", "EUR", 1050])
    eq([(i["sku"], i["qty"], i[e.unit]) for i in first.body["items"]],
       [("S0", 2, 505), ("S1", 1, 40)])
    s = e.st("A-1")
    eq([s["state"], s["remote_id"], s["attempts"]], ["sent", "r-A-1", 1])
    eq(e.run("list").lines, ["A-1 sent EUR 10.50", "B-1 sent EUR 1.00"])


@case("c0-send-only-pending-once")
def _(e):
    e.cfg()
    e.seed("A-1", "sent", remote_id="r", attempts=1)
    e.seed("A-2", "failed", attempts=3)
    e.seed("A-3", "pending")
    e.seed("A-4", "cancelled")
    e.seed("A-5", "confirmed", remote_id="r", attempts=1)
    e.seed("A-6", "rejected", attempts=1)
    r = e.run("send")
    eq(r.lines, ["A-3 sent", "sent=1 rejected=0 failed=0"])
    r = e.run("send")
    eq([r.code, r.lines], [0, ["sent=0 rejected=0 failed=0"]])
    eq([p.body["id"] for p in e.api.requests], ["A-3"])


@case("c0-send-rejected")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("A-2"), ol("A-3"))
    e.api.handler = by_id({"A-1": (422, {"error": "bad address"}), "A-2": (422, {})})
    r = e.run("send")
    eq(r.lines, ["A-1 rejected", "A-2 rejected", "A-3 sent", "sent=1 rejected=2 failed=0"])
    eq(r.code, 0)
    eq([e.st("A-1")["state"], e.st("A-1")["reason"]], ["rejected", "bad address"])
    eq([e.st("A-2")["state"], e.st("A-2")["reason"]], ["rejected", ""])
    ok("reason: bad address" in e.run("show", "A-1").lines, "reason shown")
    ok(not any(l.startswith("reason") for l in e.run("show", "A-2").lines), "no reason")
    eq(len(e.api.requests), 3)


@case("c0-send-accepted-statuses")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("A-2"), ol("A-3"))
    e.api.handler = by_id({"A-1": (409, {"remote_id": "old-9"}),
                           "A-2": (200, {"remote_id": "x-2"})})
    r = e.run("send")
    eq(r.lines, ["A-1 sent", "A-2 sent", "A-3 sent", "sent=3 rejected=0 failed=0"])
    eq([e.st(i)["remote_id"] for i in ("A-1", "A-2", "A-3")], ["old-9", "x-2", "r-A-3"])
    eq(len(e.api.requests), 3)


@case("c0-send-retry-then-ok")
def _(e):
    e.cfg(max_attempts=3)
    e.imp(ol("A-1", [(1, 777)]))
    e.api.handler = seq_handler([(500, {"error": "boom"}), (429, {})])
    r = e.run("send")
    eq(r.lines, ["A-1 sent", "sent=1 rejected=0 failed=0"])
    eq(r.code, 0)
    eq([e.st("A-1")["state"], e.st("A-1")["attempts"]], ["sent", 3])
    eq([p.headers.get("idempotency-key") for p in e.api.requests],
       [e.idem("A-1", 777)] * 3)
    eq(e.journal(), ["1 A-1 - pending", "2 A-1 pending sent"])


@case("c0-send-failed-after-max")
def _(e):
    e.cfg(max_attempts=2)
    e.imp(ol("A-1"), ol("B-1"))
    e.api.handler = lambda req: (503, {"error": "down"})
    r = e.run("send")
    eq(r.lines, ["A-1 failed", "B-1 failed", "sent=0 rejected=0 failed=2"])
    eq(r.code, 1)
    eq([p.body["id"] for p in e.api.requests], ["A-1", "A-1", "B-1", "B-1"])
    eq([e.st("A-1")["state"], e.st("A-1")["attempts"]], ["failed", 2])
    eq(e.run("send").lines, ["sent=0 rejected=0 failed=0"])
    eq(len(e.api.requests), 4, "failed orders are not sent again by themselves")
    e.api.handler = e.api.default
    r = e.run("retry", "--all")
    eq([r.code, r.lines], [0, ["A-1 pending", "B-1 pending"]])
    r = e.run("send")
    eq([r.code, r.lines], [0, ["A-1 sent", "B-1 sent", "sent=2 rejected=0 failed=0"]])
    eq(e.st("A-1")["attempts"], 3)


@case("c0-send-network-error")
def _(e):
    e.cfg(max_attempts=2)
    e.imp(ol("A-1"), ol("A-2"))
    e.api.handler = by_id({"A-1": DROP})
    r = e.run("send")
    eq(r.lines, ["A-1 failed", "A-2 sent", "sent=1 rejected=0 failed=1"])
    eq(r.code, 1)
    eq(len(e.api.requests), 3)
    eq([e.st("A-1")["state"], e.st("A-1")["attempts"]], ["failed", 2])


@case("c0-send-unusable-answer")
def _(e):
    e.cfg(max_attempts=1)
    e.imp(ol("A-1"), ol("A-2"), ol("A-3"), ol("A-4"), ol("A-5"))
    e.api.handler = by_id({"A-1": (201, "this is not json"), "A-2": (201, {"remote_id": ""}),
                           "A-3": (201, {"remote_id": 5}), "A-4": (200, "[1]"),
                           "A-5": (404, {"remote_id": "r-5"})})
    r = e.run("send")
    eq(r.lines, ["A-%d failed" % n for n in range(1, 6)] + ["sent=0 rejected=0 failed=5"])
    eq(r.code, 1)
    eq(len(e.api.requests), 5)


@case("c0-auth-stops-run")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = by_id({"B-1": (401, {"error": "bad key"})})
    r = e.run("send")
    eq(r.code, 4)
    eq(r.lines[0], "A-1 sent")
    ok(not any(l.startswith("B-1") or l.startswith("C-1") for l in r.lines), "no B/C line")
    eq([p.body["id"] for p in e.api.requests], ["A-1", "B-1"])
    eq([e.st("A-1")["state"], e.st("B-1")["state"], e.st("C-1")["state"]],
       ["sent", "pending", "pending"])
    eq([e.st("B-1")["attempts"], e.st("C-1")["attempts"]], [1, 0])
    ok(not e.exists(e.sp("lock")), "lock removed")
    e.api.handler = lambda req: (403, {})
    eq(e.run("send").code, 4)
    r = e.run("check")
    eq(r.code, 4)
    eq(e.st("A-1")["state"], "sent")
    eq(len(e.api.gets()), 1)
    eq(e.journal()[3:], ["4 A-1 pending sent"])


@case("c0-check-basic")
def _(e):
    e.cfg()
    e.seed("A-1", "sent", remote_id="ra", attempts=1)
    e.seed("B-1", "sent", remote_id="rb", attempts=1)
    e.seed("C-1", "sent", remote_id="rc", attempts=1)
    e.seed("P-1", "pending")
    e.seed("F-1", "failed", attempts=3)
    table = {"/v1/orders/ra": {"status": "confirmed"},
             "/v1/orders/rb": {"status": "rejected", "reason": "no stock"},
             "/v1/orders/rc": {"status": "processing"}}
    e.api.handler = lambda req: (200, table[req.path])
    r = e.run("check")
    eq(r.lines, ["A-1 confirmed", "B-1 rejected", "C-1 waiting",
                 "confirmed=1 rejected=1 waiting=1 errors=0"])
    eq(r.code, 0)
    eq([(q.method, q.path) for q in e.api.requests],
       [("GET", "/v1/orders/ra"), ("GET", "/v1/orders/rb"), ("GET", "/v1/orders/rc")])
    eq(e.api.requests[0].headers.get("authorization"), "Bearer " + KEY)
    eq([e.st(i)["state"] for i in ("A-1", "B-1", "C-1", "P-1", "F-1")],
       ["confirmed", "rejected", "sent", "pending", "failed"])
    eq(e.st("B-1")["reason"], "no stock")
    eq(e.journal(), ["1 A-1 sent confirmed", "2 B-1 sent rejected"])


@case("c0-check-error-stays-sent")
def _(e):
    e.cfg(max_attempts=2)
    e.seed("A-1", "sent", remote_id="ra", attempts=1)
    e.seed("B-1", "sent", remote_id="rb", attempts=1)
    e.seed("C-1", "sent", remote_id="rc", attempts=1)
    table = {"/v1/orders/ra": (500, {"error": "boom"}),
             "/v1/orders/rb": (200, {"status": "shipped"}),
             "/v1/orders/rc": (200, {"status": "confirmed"})}
    e.api.handler = lambda req: table[req.path]
    r = e.run("check")
    eq(r.lines, ["A-1 error", "B-1 error", "C-1 confirmed",
                 "confirmed=1 rejected=0 waiting=0 errors=2"])
    eq(r.code, 1)
    eq(len(e.api.requests), 5)
    eq([e.st("A-1")["state"], e.st("A-1")["attempts"]], ["sent", 1])
    eq(e.st("B-1")["state"], "sent")


@case("c0-cancel-rules")
def _(e):
    e.cfg()
    e.seed("P-1", "pending")
    e.seed("F-1", "failed", attempts=3)
    e.seed("S-1", "sent", remote_id="r", attempts=1)
    e.seed("C-1", "confirmed", remote_id="r", attempts=1)
    r = e.run("cancel", "P-1")
    eq([r.code, r.lines], [0, ["P-1 cancelled"]])
    r = e.run("cancel", "F-1")
    eq([r.code, r.lines], [0, ["F-1 cancelled"]])
    for name in ("S-1", "C-1", "nope", "P-1"):
        r = e.run("cancel", name)
        eq([r.code, r.out], [1, ""], "cancel " + name)
    eq(e.run("cancel").code, 2)
    eq([e.st(i)["state"] for i in ("P-1", "F-1", "S-1", "C-1")],
       ["cancelled", "cancelled", "sent", "confirmed"])
    eq(e.journal(), ["1 P-1 pending cancelled", "2 F-1 failed cancelled"])
    eq(len(e.api.requests), 0)


@case("c0-retry-rules")
def _(e):
    e.cfg()
    e.seed("F-1", "failed", attempts=3)
    e.seed("F-2", "failed", attempts=2)
    e.seed("P-1", "pending")
    for name in ("P-1", "nope"):
        r = e.run("retry", name)
        eq([r.code, r.out], [1, ""], "retry " + name)
    r = e.run("retry", "F-2")
    eq([r.code, r.lines], [0, ["F-2 pending"]])
    r = e.run("retry", "--all")
    eq([r.code, r.lines], [0, ["F-1 pending"]])
    r = e.run("retry", "--all")
    eq([r.code, r.lines], [0, []])
    eq([e.st("F-1")["state"], e.st("F-1")["attempts"]], ["pending", 3])
    eq(e.journal(), ["1 F-2 failed pending", "2 F-1 failed pending"])


@case("c0-purge")
def _(e):
    e.cfg()
    for name, state in (("A-1", "pending"), ("A-2", "sent"), ("A-3", "failed"),
                        ("A-4", "confirmed"), ("A-5", "rejected"), ("A-6", "cancelled")):
        e.seed(name, state, remote_id="r" if state in ("sent", "confirmed") else "")
    r = e.run("purge")
    eq([r.code, r.lines], [0, ["purged 3"]])
    eq(sorted(os.listdir(e.path(e.sp("orders")))), ["A-1.json", "A-2.json", "A-3.json"])
    eq(e.journal(), ["1 A-4 confirmed -", "2 A-5 rejected -", "3 A-6 cancelled -"])
    eq(e.run("purge").lines, ["purged 0"])
    eq(len(e.run("list").lines), 3)


def seed_report(e):
    e.cfg(currencies=["USD", "EUR"])
    e.seed("A-1", "pending", items=((1, 100),))
    e.seed("A-2", "cancelled", items=((1, 7),))
    e.seed("A-3", "pending", items=((1, 250),))
    e.seed("A-4", "sent", items=((1, 5),), remote_id="r")
    e.seed("A-5", "failed", items=((2, 1000),), cur="USD")
    e.seed("A-6", "pending", items=((1, 1),), cur="USD")
    e.seed("A-7", "rejected", items=((1, 300),))
    e.seed("A-8", "confirmed", items=((1, 9900),), remote_id="r")
    e.seed("A-9", "failed", items=((1, 1234),))


@case("c0-report", hi=3)
def _(e):
    seed_report(e)
    r = e.run("report")
    eq(r.lines, ["EUR pending 2 3.50", "EUR sent 1 0.05", "EUR confirmed 1 99.00",
                 "EUR rejected 1 3.00", "EUR failed 1 12.34", "EUR cancelled 1 0.07",
                 "USD pending 1 0.01", "USD failed 1 20.00", "orders 9"])
    eq(r.code, 0)


@case("c0-report-overflow", hi=3)
def _(e):
    e.cfg(max_order_cents=BIG)
    for n in range(92):
        e.seed("A-%03d" % n, "pending", items=((1000000, 1000000000),) * 100)
    e.seed("B-1", "sent", items=((1, 150),), remote_id="r")
    eq(e.run("report").lines, ["EUR pending 92 92000000000000000.00",
                               "EUR sent 1 1.50", "orders 93"])
    e.seed("A-092", "pending", items=((1000000, 1000000000),) * 100)
    r = e.run("report")
    eq(r.lines, ["EUR pending 93 overflow", "EUR sent 1 1.50", "orders 94"])
    eq(r.code, 0)


@case("c0-journal")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("B-1"))
    e.api.handler = by_id({"B-1": (422, {"error": "no"})})
    e.run("send")
    e.imp(ol("C-1"))
    e.run("cancel", "C-1")
    e.api.handler = e.api.default
    e.run("check")
    e.run("purge")
    expected = ["1 A-1 - pending", "2 B-1 - pending", "3 A-1 pending sent",
                "4 B-1 pending rejected", "5 C-1 - pending", "6 C-1 pending cancelled",
                "7 A-1 sent confirmed", "8 A-1 confirmed -", "9 B-1 rejected -",
                "10 C-1 cancelled -"]
    eq(e.journal(), expected)
    eq(e.run("log").lines, expected)
    eq(e.run("log", "B-1").lines, [expected[1], expected[3], expected[8]])
    e.imp(ol("D-1"))
    eq(e.journal()[-1], "11 D-1 - pending")


@case("c0-lock-busy")
def _(e):
    e.cfg()
    e.seed("P-1", "pending")
    e.seed("F-1", "failed", attempts=3)
    e.seed("S-1", "sent", remote_id="r", attempts=1)
    e.seed("C-1", "cancelled")
    e.write("new.jsonl", ol("N-1") + "\n")
    e.write(e.sp("lock"), "locked\n")
    before = e.snapshot()
    for args in (["import", "new.jsonl"], ["send"], ["check"], ["cancel", "P-1"],
                 ["retry", "F-1"], ["retry", "--all"], ["purge"]):
        r = e.run(*args)
        eq([r.code, r.out], [5, ""], " ".join(args))
    eq(e.snapshot(), before, "nothing changed")
    eq(len(e.api.requests), 0)
    eq(len(e.run("list").lines), 4)
    eq(e.run("report").code, 0)


@case("c0-lock-released")
def _(e):
    e.cfg(max_attempts=1)
    e.imp(ol("A-1"), "garbage")
    ok(not e.exists(e.sp("lock")), "after import with invalid lines")
    e.api.handler = lambda req: (500, {})
    eq(e.run("send").code, 1)
    ok(not e.exists(e.sp("lock")), "after failed send")
    eq(e.run("cancel", "nope").code, 1)
    ok(not e.exists(e.sp("lock")), "after refused cancel")
    eq(e.run("retry", "--all").code, 0)
    e.api.handler = lambda req: (401, {})
    eq(e.run("send").code, 4)
    ok(not e.exists(e.sp("lock")), "after auth stop")
    e.write(e.sp("orders", "Z-1.json"), "{broken")
    eq(e.run("purge").code, 3)
    ok(not e.exists(e.sp("lock")), "after corrupt state")


@case("c0-corrupt-state")
def _(e):
    e.cfg()
    e.seed("G-1", "pending")
    good = e.seed("X-1", "pending")
    name = e.sp("orders", "X-1.json")

    def variant(**change):
        data = dict(good)
        for key, value in change.items():
            if value is None:
                del data[key]
            else:
                data[key] = value
        return json.dumps(data)

    variants = [
        "{broken", "[]", variant(attempts=None), variant(state="bogus"),
        variant(**{e.total_name: 99}), variant(id="Y-1"), variant(attempts="1"),
        variant(currency="USD"), variant(items=[]), variant(reason=None),
        variant(customer=5),
    ]
    for index, text in enumerate(variants):
        e.write(name, text)
        r = e.run("list")
        eq([r.code, r.out], [3, ""], "list with variant %d" % index)
        if index % 3 == 0:
            before = e.snapshot()
            eq(e.run("send").code, 3, "send with variant %d" % index)
            eq(e.run("cancel", "G-1").code, 3, "cancel with variant %d" % index)
            eq(e.snapshot(), before, "nothing changed")
    eq(len(e.api.requests), 0, "no request with corrupt state")
    e.write(name, json.dumps(good))
    eq(e.run("list").code, 0)


@case("c0-key-never-leaks")
def _(e):
    e.cfg(max_attempts=2)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = by_id({
        "A-1": (422, {"error": "key %s may not order" % KEY}),
        "B-1": (500, {"error": "token=%s rejected upstream" % KEY})})
    eq(e.run("send").code, 1)
    eq(e.st("A-1")["reason"], "key [redacted] may not order")
    e.api.handler = lambda req: (200, {"status": "rejected", "reason": KEY + "!" + KEY})
    eq(e.run("check").code, 0)
    eq(e.st("C-1")["reason"], "[redacted]![redacted]")
    e.api.handler = lambda req: (401, {"error": "unknown key " + KEY})
    e.run("retry", "--all")
    eq(e.run("send").code, 4)
    for args in (["show", "A-1"], ["show", "C-1"], ["list"], ["report"], ["log"]):
        e.run(*args)
    eq(e.leaks(KEY), [], "places where the key appears")


@case("c0-key-missing")
def _(e):
    e.cfg()
    e.seed("P-1", "pending")
    e.seed("S-1", "sent", remote_id="r", attempts=1)
    for command in ("send", "check"):
        r = e.run(command, key=None)
        eq([r.code, r.out], [2, ""], command)
    eq(len(e.api.requests), 0)
    eq(e.run("list", key=None).code, 0)
    eq(e.run("cancel", "P-1", key=None).code, 0)


@case("c0-config")
def _(e):
    eq(e.run("list").code, 2, "no config file")
    e.write("ordq.json", "{bad")
    eq(e.run("list").code, 2, "config not JSON")
    e.write("ordq.json", "[]")
    eq(e.run("list").code, 2, "config not an object")
    for change in ({"colour": "red"}, {"max_attempts": 0}, {"max_attempts": 11},
                   {"retry_wait_ms": -1}, {"api_url": None}, {"currencies": []},
                   {"currencies": ["eur"]}, {"currencies": ["EUR", "EUR"]},
                   {"max_attempts": "3"}, {"max_order_cents": 0}, {"timeout_ms": 5}):
        e.state_dir = "state"
        e.cfg(**change)
        r = e.run("list")
        eq([r.code, r.out], [2, ""], "config %r" % (change,))
    os.remove(e.path("ordq.json"))
    e.cfg(name="other.json", state_dir="queue", max_attempts=10, timeout_ms=60000,
          currencies=["GBP"])
    r = e.run("--config", "other.json", "import", "-", stdin=ol("A-1", cur="GBP") + "\n")
    eq([r.code, r.lines[0]], [0, "A-1 imported"])
    ok(e.exists("queue/orders/A-1.json"), "state_dir is used")
    ok(not e.exists("state"), "default state dir not created")
    eq(e.run("--config", "other.json", "list").lines, ["A-1 pending GBP 1.00"])


@case("c0-no-tmp-files")
def _(e):
    e.cfg(max_attempts=1)
    e.imp(ol("A-1"), ol("A-2"), ol("A-3"), ol("A-4"))
    e.api.handler = by_id({"A-2": (422, {"error": "no"}), "A-3": (500, {})})
    e.run("send")
    e.run("cancel", "A-3")
    e.api.handler = e.api.default
    e.run("check")
    e.run("purge")
    e.run("send")
    names = sorted(e.snapshot())
    eq([n for n in names if n.endswith(".tmp")], [])
    ok(not e.exists(e.sp("lock")), "lock removed")
    eq(e.run("list").lines, [])


@case("c0-usage-and-empty-queue")
def _(e):
    e.cfg()
    for args in ([], ["frobnicate"], ["show"], ["send", "extra"], ["--config"],
                 ["import"], ["purge", "x"]):
        r = e.run(*args)
        eq([r.code, r.out], [2, ""], "usage %r" % (args,))
    eq(e.run("list").out, "")
    eq(e.run("report").lines, ["orders 0"])
    eq(e.run("log").out, "")
    r = e.run("send")
    eq([r.code, r.lines], [0, ["sent=0 rejected=0 failed=0"]])
    r = e.run("check")
    eq([r.code, r.lines], [0, ["confirmed=0 rejected=0 waiting=0 errors=0"]])
    eq(e.run("purge").lines, ["purged 0"])
    eq(len(e.api.requests), 0)


@case("c0-readonly-commands-change-nothing")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("A-2"))
    e.run("send")
    before = e.snapshot()
    for args in (["list"], ["list", "--state", "sent"], ["show", "A-1"], ["report"],
                 ["log"], ["log", "A-2"]):
        eq(e.run(*args).code, 0, " ".join(args))
    eq(e.snapshot(), before)
