"""Cases for change 5: receipts (a second secret) and key ids."""

import json

from harness import KEY, case, eq, ok, ol, sha
from c0 import by_id

RA = "rcpt-9d41c7aa03"
RB = "rcpt-55e0b1f2c8"
KEY_ID = sha(KEY)[:12]


def with_receipts(table):
    """Accept every order; orders in the table get that receipt."""
    def handler(req):
        if req.method != "POST":
            return 200, {"status": "processing"}
        answer = {"remote_id": "r-" + req.body["id"]}
        if req.body["id"] in table:
            answer["receipt"] = table[req.body["id"]]
        return 201, answer
    return handler


@case("c5-receipt-stored-and-sent-with-check")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = with_receipts({"A-1": RA, "C-1": RB})
    eq(e.run("send").lines, ["A-1 sent", "B-1 sent", "C-1 sent", "sent=3 rejected=0 failed=0"])
    eq([e.st(n)["receipt"] for n in ("A-1", "B-1", "C-1")], [RA, "", RB])
    eq(e.run("check").lines, ["A-1 waiting", "B-1 waiting", "C-1 waiting",
                              "confirmed=0 rejected=0 waiting=3 errors=0"])
    gets = e.api.gets()
    eq([g.path for g in gets], ["/v1/orders/r-A-1", "/v1/orders/r-B-1", "/v1/orders/r-C-1"])
    eq([g.headers.get("x-receipt") for g in gets], [RA, None, RB])
    eq(gets[0].headers.get("authorization"), "Bearer " + KEY)
    ok(all("x-receipt" not in p.headers for p in e.api.posts()), "no receipt on POST")


@case("c5-receipt-from-every-accepting-answer")
def _(e):
    e.cfg()
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"))
    e.api.handler = by_id({"A-1": (409, {"remote_id": "ra", "receipt": RA}),
                           "B-1": (200, {"remote_id": "rb", "receipt": RB}),
                           "C-1": (201, {"remote_id": "rc"}),
                           "D-1": (422, {"error": "no", "receipt": "rcpt-unused"})})
    eq(e.run("send").lines, ["A-1 sent", "B-1 sent", "C-1 sent", "D-1 rejected",
                             "sent=3 rejected=1 failed=0"])
    eq([e.st(n)["receipt"] for n in ("A-1", "B-1", "C-1")], [RA, RB, ""])
    e.api.handler = e.api.default
    e.run("check")
    eq([g.headers.get("x-receipt") for g in e.api.gets()], [RA, RB, None])


@case("c5-receipt-never-shown")
def _(e):
    e.cfg(max_attempts=2)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"))
    e.api.handler = with_receipts({"A-1": RA, "B-1": RB})
    e.run("send")

    def echo(req):
        receipt = req.headers.get("x-receipt", "none")
        if req.path.endswith("r-A-1"):
            return 200, {"status": "rejected", "reason": "receipt " + receipt + " is revoked"}
        if req.path.endswith("r-B-1"):
            return 500, {"error": "cannot verify " + receipt + " for " + KEY}
        return 200, {"status": "confirmed"}

    e.api.handler = echo
    r = e.run("check")
    eq(r.lines, ["A-1 rejected", "B-1 error", "C-1 confirmed",
                 "confirmed=1 rejected=1 waiting=0 errors=1"])
    eq(e.st("A-1")["reason"], "receipt [redacted] is revoked")
    for args in (["show", "A-1"], ["show", "B-1"], ["list"], ["report"], ["log"], ["runs"]):
        eq(e.run(*args).code, 0, " ".join(args))
    eq(e.leaks(RA), [e.sp("orders", "A-1.json")], "where receipt A appears")
    eq(e.leaks(RB), [e.sp("orders", "B-1.json")], "where receipt B appears")
    eq(e.leaks(KEY), [])
    eq(e.st("B-1")["receipt"], RB)
    eq(e.run("purge").lines, ["purged 2"])
    eq(e.leaks(RA), [], "receipt gone with the purged order")


@case("c5-show-has-receipt-line")
def _(e):
    e.cfg()
    e.seed("A-1", "rejected", items=((2, 500), (1, 250)), attempts=3, remote_id="r-77",
           reason="bad address", customer="Bolt Ltd", receipt=RA)
    e.seed("A-2", "pending")
    e.seed("A-3", "sent", remote_id="r-3", attempts=1, receipt=RB)
    eq(e.run("show", "A-1").lines, [
        "id: A-1", "state: rejected", "customer: Bolt Ltd", "currency: EUR",
        "total: 12.50", "items: 2", "attempts: 3", "receipt: yes", "remote_id: r-77",
        "reason: bad address"])
    eq(e.run("show", "A-2").lines, [
        "id: A-2", "state: pending", "customer: acme", "currency: EUR",
        "total: 1.00", "items: 1", "attempts: 0", "receipt: no"])
    eq(e.run("show", "A-3").lines[7:], ["receipt: yes", "remote_id: r-3"])


@case("c5-state-files-without-receipt-field")
def _(e):
    e.cfg(currencies=["EUR", "USD"])
    for name, fmt in (("A-1", 1), ("A-2", 2)):
        data = e.seed(name, "sent", items=((1, 300),), remote_id="r-" + name, attempts=1, fmt=fmt)
        data.pop("receipt", None)
        e.write(e.sp("orders", name + ".json"), json.dumps(data))
    data = e.seed("A-3", "pending", fmt=2)
    data.pop("receipt", None)
    e.write(e.sp("orders", "A-3.json"), json.dumps(data))
    eq(e.run("list").lines, ["A-1 sent EUR 3.00", "A-2 sent EUR 3.00", "A-3 pending EUR 1.00"])
    ok("receipt: no" in e.run("show", "A-1").lines, "show")
    e.api.handler = lambda req: (200, {"status": "processing"})
    eq(e.run("check").lines[-1], "confirmed=0 rejected=0 waiting=2 errors=0")
    ok(all("x-receipt" not in g.headers for g in e.api.gets()), "no header without receipt")
    e.api.handler = with_receipts({"A-3": RA})
    eq(e.run("send").lines[0], "A-3 sent")
    eq(e.st("A-3")["receipt"], RA)
    e.api.handler = e.api.default
    eq(e.run("check").lines[-1], "confirmed=3 rejected=0 waiting=0 errors=0")
    eq([e.st(n)["receipt"] for n in ("A-1", "A-2", "A-3")], ["", "", RA])
    eq(e.st("A-1")["v"], 2)


@case("c5-receipt-field-is-checked")
def _(e):
    e.cfg()
    data = e.seed("A-1", "sent", remote_id="r", attempts=1, receipt=RA)
    eq(e.run("list").code, 0)
    for bad in (5, None, ["x"]):
        data["receipt"] = bad
        e.write(e.sp("orders", "A-1.json"), json.dumps(data))
        r = e.run("list")
        eq([r.code, r.out], [3, ""], "receipt %r" % (bad,))
    eq(e.run("check").code, 3)
    eq(len(e.api.requests), 0)


@case("c5-receipt-survives-later-saves")
def _(e):
    e.cfg(max_attempts=1)
    e.imp(ol("A-1"), ol("B-1"))
    e.api.handler = with_receipts({"A-1": RA, "B-1": RB})
    e.run("send")
    e.api.handler = lambda req: (200, {"status": "confirmed"}) if req.path.endswith("A-1") \
        else (500, {})
    eq(e.run("check").lines, ["A-1 confirmed", "B-1 error",
                              "confirmed=1 rejected=0 waiting=0 errors=1"])
    eq([e.st("A-1")["state"], e.st("A-1")["receipt"]], ["confirmed", RA])
    e.run("check")
    eq([g.headers.get("x-receipt") for g in e.api.gets()], [RA, RB, RB])
    eq(e.journal()[-1], "5 A-1 sent confirmed")


@case("c5-run-records-have-key-id")
def _(e):
    e.cfg(max_attempts=1, stop_after=1)
    e.imp(ol("A-1"), ol("B-1"), ol("C-1"), ol("D-1"))
    e.api.handler = by_id({"B-1": (500, {})})
    eq(e.run("send").code, 1)
    e.api.handler = lambda req: (401, {})
    eq(e.run("send", key="another-key-42").code, 4)
    eq(e.run("check", key="another-key-42").code, 4)
    e.api.handler = e.api.default
    eq(e.run("check").code, 0)
    other = sha("another-key-42")[:12]
    records = [json.loads(e.read(e.sp("runs", "%d.json" % n))) for n in (1, 2, 3, 4)]
    eq([r.get("key_id") for r in records], [KEY_ID, other, other, KEY_ID])
    eq([r["outcome"] for r in records], ["stopped", "auth", "auth", "complete"])
    eq(records[0], {"run": 1, "command": "send", "outcome": "stopped", "key_id": KEY_ID,
                    "counts": {"sent": 1, "rejected": 0, "failed": 1},
                    "orders": ["A-1", "B-1"]})
    eq(e.run("runs").lines, [
        "1 send stopped sent=1 rejected=0 failed=1 key=" + KEY_ID,
        "2 send auth sent=0 rejected=0 failed=0 key=" + other,
        "3 check auth confirmed=0 rejected=0 waiting=0 errors=0 key=" + other,
        "4 check complete confirmed=1 rejected=0 waiting=0 errors=0 key=" + KEY_ID])
    eq(e.leaks(KEY), [])
    eq(e.leaks("another-key-42"), [])


@case("c5-runs-with-old-records")
def _(e):
    e.cfg()
    e.write(e.sp("runs", "1.json"), json.dumps(
        {"run": 1, "command": "send", "outcome": "stopped", "orders": ["A-1"],
         "counts": {"sent": 0, "rejected": 0, "failed": 1}}))
    e.write(e.sp("runs", "2.json"), json.dumps(
        {"run": 2, "command": "check", "outcome": "complete", "orders": [],
         "counts": {"confirmed": 0, "rejected": 0, "waiting": 0, "errors": 0}}))
    eq(e.run("send").code, 0)
    r = e.run("runs")
    eq([r.code, r.lines], [0, [
        "1 send stopped sent=0 rejected=0 failed=1 key=-",
        "2 check complete confirmed=0 rejected=0 waiting=0 errors=0 key=-",
        "3 send complete sent=0 rejected=0 failed=0 key=" + KEY_ID]])
    ok("key_id" not in json.loads(e.read(e.sp("runs", "1.json"))), "old record left alone")


@case("c5-whoami")
def _(e):
    e.cfg()
    r = e.run("whoami")
    eq([r.code, r.lines], [0, [KEY_ID]])
    r = e.run("whoami", key="k")
    eq([r.code, r.lines], [0, [sha("k")[:12]]])
    r = e.run("whoami", key=None)
    eq([r.code, r.out], [2, ""])
    eq(e.run("whoami", "extra").code, 2)
    e.seed("A-1", "pending")
    e.write(e.sp("lock"), "locked\n")
    before = e.snapshot()
    eq(e.run("whoami").lines, [KEY_ID])
    eq(e.snapshot(), before, "whoami changes nothing")
    eq(len(e.api.requests), 0)
    eq(e.leaks(KEY), [])
