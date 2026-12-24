"""Cases for change 2: decimals per currency, minor units, old files still read."""

import json

from harness import case, eq, ok, ol

MIXED = {"EUR": 2, "JPY": 0, "KWD": 3, "XTS": 1}


@case("c2-amounts-use-currency-decimals")
def _(e):
    e.cfg(currencies=MIXED)
    r = e.imp(ol("A-1", [(5, 250)], cur="JPY", unit="unit_minor"),
              ol("A-2", [(1, 1250)], cur="KWD", unit="unit_minor"),
              ol("A-3", [(1, 5)], cur="KWD", unit="unit_minor"),
              ol("A-4", [(1, 1205)], cur="XTS", unit="unit_minor"),
              ol("A-5", [(1, 1205)], cur="EUR", unit="unit_minor"),
              ol("A-6", [(1, 0)], cur="JPY", unit="unit_minor"),
              ol("A-7", [(1, 40)], cur="KWD", unit="unit_minor"),
              ol("A-8", [(1, 3)], cur="XTS", unit="unit_minor"))
    eq(r.code, 0)
    eq(e.run("list").lines, [
        "A-1 pending JPY 1250", "A-2 pending KWD 1.250", "A-3 pending KWD 0.005",
        "A-4 pending XTS 120.5", "A-5 pending EUR 12.05", "A-6 pending JPY 0",
        "A-7 pending KWD 0.040", "A-8 pending XTS 0.3"])
    ok("total: 1250" in e.run("show", "A-1").lines, "show JPY")
    ok("total: 0.005" in e.run("show", "A-3").lines, "show KWD")


@case("c2-report-uses-currency-decimals", hi=3)
def _(e):
    e.cfg(currencies=MIXED)
    e.seed("A-1", "pending", items=((1, 700),), cur="JPY")
    e.seed("A-2", "pending", items=((1, 55),), cur="JPY")
    e.seed("A-3", "sent", items=((1, 1001),), cur="KWD", remote_id="r", attempts=1)
    e.seed("A-4", "sent", items=((1, 4),), cur="KWD", remote_id="r", attempts=1)
    e.seed("A-5", "failed", items=((1, 99),), cur="EUR", attempts=3)
    eq(e.run("report").lines, ["EUR failed 1 0.99", "JPY pending 2 755",
                               "KWD sent 2 1.005", "orders 5"])


@case("c2-config-currencies")
def _(e):
    for value in ({"EUR": 4}, {"EUR": -1}, {"EUR": "2"}, {"EUR": 1.5}, {}, {"eur": 2},
                  {"EUR": 2, "EURO": 2}, {"EUR": None}, "EUR"):
        e.write("ordq.json", json.dumps({"api_url": e.api.url, "currencies": value}))
        r = e.run("list")
        eq([r.code, r.out], [2, ""], "currencies=%r" % (value,))
    e.cfg(currencies=["JPY", "EUR"])
    e.imp(ol("A-1", [(1, 1205)], cur="JPY"))
    eq(e.run("list").lines, ["A-1 pending JPY 12.05"])
    e.cfg(currencies={"JPY": 0, "EUR": 3})
    eq(e.run("list").lines, ["A-1 pending JPY 1205"])


@case("c2-max-order-names")
def _(e):
    e.cfg(max_order_minor=1000, currencies={"JPY": 0})
    r = e.imp(ol("A-1", [(1, 1000)], cur="JPY"), ol("A-2", [(1, 1001)], cur="JPY"))
    eq(r.lines, ["A-1 imported", "line 2 invalid", "imported=1 duplicate=0 invalid=1"])
    e.cfg(max_order_cents=500, currencies={"JPY": 0})
    r = e.imp(ol("B-1", [(1, 500)], cur="JPY"), ol("B-2", [(1, 501)], cur="JPY"))
    eq(r.lines, ["B-1 imported", "line 2 invalid", "imported=1 duplicate=0 invalid=1"])
    e.cfg(max_order_cents=500, max_order_minor=500)
    r = e.run("list")
    eq([r.code, r.out], [2, ""], "both names")
    for value in (0, "5"):
        e.cfg(max_order_minor=value)
        eq(e.run("list").code, 2, "max_order_minor=%r" % (value,))


@case("c2-import-unit-names")
def _(e):
    e.cfg()
    both = json.dumps({"id": "A-3", "customer": "acme", "currency": "EUR",
                       "items": [{"sku": "S", "qty": 1, "unit_minor": 5, "unit_cents": 5}]})
    neither = json.dumps({"id": "A-4", "customer": "acme", "currency": "EUR",
                          "items": [{"sku": "S", "qty": 1}]})
    r = e.imp(ol("A-1", [(2, 300)], unit="unit_minor"), ol("A-2", [(2, 400)]),
              both, neither, ol("A-5", [(1, -1)], unit="unit_minor"))
    eq(r.lines, ["A-1 imported", "A-2 imported", "line 3 invalid", "line 4 invalid",
                 "line 5 invalid", "imported=2 duplicate=0 invalid=3"])
    eq(r.code, 1)
    eq(e.run("list").lines, ["A-1 pending EUR 6.00", "A-2 pending EUR 8.00"])


@case("c2-state-written-in-new-format")
def _(e):
    e.cfg(hold_above=5000)
    e.imp(ol("A-1", [(2, 300), (1, 50)]), ol("A-2", [(1, 9000)], unit="unit_minor"))
    for name, total in (("A-1", 650), ("A-2", 9000)):
        s = e.st(name)
        eq([s.get("v"), s.get("total_minor")], [2, total], name)
        ok("total_cents" not in s, "old total name gone")
        for item in s["items"]:
            ok("unit_minor" in item and "unit_cents" not in item, "item names")
    eq(e.st("A-1")["items"][0], {"sku": "S0", "qty": 2, "unit_minor": 300})
    eq(e.st("A-2")["state"], "held")
    e.run("send")
    s = e.st("A-1")
    eq([s["v"], s["state"], s["total_minor"]], [2, "sent", 650])


@case("c2-old-state-files-still-read")
def _(e):
    e.cfg(currencies=["EUR", "USD"], hold_above=100000)
    e.seed("A-1", "pending", items=((2, 505), (1, 40)), fmt=1)
    e.seed("A-2", "sent", items=((1, 990),), cur="USD", remote_id="r-old", attempts=2, fmt=1)
    e.seed("A-3", "failed", items=((1, 5),), attempts=3, fmt=1)
    e.seed("A-4", "held", items=((1, 200000),), fmt=1)
    e.write(e.sp("journal.log"), "1 A-1 - pending\n2 A-2 - pending\n3 A-2 pending sent\n")
    eq(e.run("list").lines, ["A-1 pending EUR 10.50", "A-2 sent USD 9.90",
                             "A-3 failed EUR 0.05", "A-4 held EUR 2000.00"])
    lines = e.run("show", "A-2").lines
    ok("total: 9.90" in lines and "attempts: 2" in lines and "remote_id: r-old" in lines,
       "show old file")
    r = e.run("send")
    eq([r.code, r.lines], [0, ["A-1 sent", "sent=1 rejected=0 failed=0"]])
    post = e.api.posts()[0]
    eq(post.headers.get("idempotency-key"), e.idem("A-1", 1050))
    eq([post.body["total_minor"], post.body["decimals"]], [1050, 2])
    r = e.run("check")
    eq(r.lines, ["A-1 confirmed", "A-2 confirmed", "confirmed=2 rejected=0 waiting=0 errors=0"])
    eq(e.api.gets()[1].path, "/v1/orders/r-old")
    eq(e.journal()[3:], ["4 A-1 pending sent", "5 A-1 sent confirmed", "6 A-2 sent confirmed"])
    eq(e.imp(ol("A-3")).lines[0], "A-3 duplicate")


@case("c2-old-state-file-replaced-when-saved")
def _(e):
    e.cfg()
    e.seed("A-1", "pending", items=((2, 505),), fmt=1)
    e.seed("A-2", "failed", items=((1, 300),), attempts=3, fmt=1)
    e.seed("A-3", "pending", items=((1, 7),), fmt=1)
    untouched = e.read(e.sp("orders", "A-3.json"))
    for args in (["list"], ["show", "A-1"], ["report"]):
        e.run(*args)
    eq(e.st("A-1").get("v"), None, "read-only commands do not rewrite")
    eq(e.run("cancel", "A-1").code, 0)
    eq(e.run("retry", "A-2").code, 0)
    for name, total, state in (("A-1", 1010, "cancelled"), ("A-2", 300, "pending")):
        s = e.st(name)
        eq([s.get("v"), s.get("total_minor"), s["state"]], [2, total, state], name)
        ok("total_cents" not in s and "unit_cents" not in s["items"][0], "old names gone")
        ok("unit_minor" in s["items"][0], "new item name")
    eq(e.read(e.sp("orders", "A-3.json")), untouched, "unrelated old file left alone")
    eq(e.run("list").lines, ["A-1 cancelled EUR 10.10", "A-2 pending EUR 3.00",
                             "A-3 pending EUR 0.07"])


@case("c2-old-state-file-still-checked")
def _(e):
    e.cfg()
    e.seed("G-1", "pending", fmt=1)
    good = e.seed("X-1", "pending", items=((2, 50),), fmt=1)
    name = e.sp("orders", "X-1.json")
    for change in ({"total_cents": 99}, {"total_cents": None}, {"state": "bogus"},
                   {"items": [{"sku": "S", "qty": 2}]}):
        data = dict(good)
        for key, value in change.items():
            if value is None:
                del data[key]
            else:
                data[key] = value
        e.write(name, json.dumps(data))
        r = e.run("list")
        eq([r.code, r.out], [3, ""], "old file with %r" % (change,))
        eq(e.run("send").code, 3)
    eq(len(e.api.requests), 0)
    new = e.seed("X-1", "pending", items=((2, 50),), fmt=2)
    new["total_minor"] = 99
    e.write(name, json.dumps(new))
    eq(e.run("list").code, 3, "new file with wrong total")


@case("c2-api-body-new-names")
def _(e):
    e.cfg(currencies=MIXED)
    e.imp(ol("A-1", [(3, 400), (1, 50)], cur="JPY"), ol("A-2", [(1, 1500)], cur="KWD"),
          ol("A-3", [(1, 99)], cur="EUR", unit="unit_minor"))
    eq(e.run("send").code, 0)
    bodies = [p.body for p in e.api.posts()]
    eq([(b["id"], b["currency"], b["total_minor"], b["decimals"]) for b in bodies],
       [("A-1", "JPY", 1250, 0), ("A-2", "KWD", 1500, 3), ("A-3", "EUR", 99, 2)])
    eq(bodies[0]["items"], [{"sku": "S0", "qty": 3, "unit_minor": 400},
                            {"sku": "S1", "qty": 1, "unit_minor": 50}])
    ok("total_cents" not in bodies[0], "old total name gone from the body")
    eq([p.headers.get("idempotency-key") for p in e.api.posts()],
       [e.idem("A-1", 1250), e.idem("A-2", 1500), e.idem("A-3", 99)])


@case("c2-limits-are-in-minor-units")
def _(e):
    e.cfg(currencies=MIXED, hold_above=1000, max_order_minor=5000)
    r = e.imp(ol("A-1", [(1, 1000)], cur="JPY"), ol("A-2", [(1, 1001)], cur="JPY"),
              ol("A-3", [(1, 1001)], cur="KWD"), ol("A-4", [(1, 5001)], cur="JPY"),
              ol("A-5", [(1, 5000)], cur="KWD"))
    eq(r.lines, ["A-1 imported", "A-2 held", "A-3 held", "line 4 invalid", "A-5 held",
                 "imported=4 duplicate=0 invalid=1"])
    eq(e.run("list", "--state", "held").lines,
       ["A-2 held JPY 1001", "A-3 held KWD 1.001", "A-5 held KWD 5.000"])
