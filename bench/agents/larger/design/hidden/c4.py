"""Cases for change 4: bigger limits, per-currency total in the report."""

import json

from harness import case, eq, ok, ol
from c0 import seed_report

E12 = 10 ** 12
NINE = 9 * 10 ** 18
FIVE = ((5000000, E12),)   # an order of 5 * 10^18
FOUR = ((4000000, E12),)


@case("c4-item-limits-raised")
def _(e):
    e.cfg(max_order_minor=NINE)
    r = e.imp(ol("A-1", [(E12, 1)]), ol("A-2", [(E12 + 1, 1)]),
              ol("A-3", [(1, E12)], unit="unit_minor"),
              ol("A-4", [(1, E12 + 1)], unit="unit_minor"),
              ol("A-5", [(1000001, 1000000001)]), ol("A-6", [(0, 5)]))
    eq(r.lines, ["A-1 imported", "line 2 invalid", "A-3 imported", "line 4 invalid",
                 "A-5 imported", "line 6 invalid", "imported=3 duplicate=0 invalid=3"])
    eq(e.run("list").lines, ["A-1 pending EUR 10000000000.00",
                             "A-3 pending EUR 10000000000.00",
                             "A-5 pending EUR 10000010010000.01"])


@case("c4-order-total-must-fit")
def _(e):
    e.cfg(max_order_minor=NINE)
    r = e.imp(
        ol("A-1", [(3000000000, 3000000000)]),             # exactly 9 * 10^18
        ol("A-2", [(4294967296, 4294967296)]),             # 2^64
        ol("A-3", [(3037000500, 3037000500)]),             # just above 2^63
        ol("A-4", [(E12, E12)]),                           # 10^24
        ol("A-5", [(5000000, E12), (5000000, E12)]),       # 10^19
        ol("A-6", [(2147483648, 2147483648)] * 4),         # 4 * 2^62 = 2^64
        ol("A-7", [(3000000000, 3000000000), (1, 1)]),     # 9 * 10^18 + 1
        ol("A-8", [(E12, 18446744)] * 2),                  # 2 * 1.8446744 * 10^19
        ol("A-9", [(2999999999, 3000000000), (1, 2999999999)]))
    eq(r.lines, ["A-1 imported"] + ["line %d invalid" % n for n in range(2, 9)]
       + ["A-9 imported", "imported=2 duplicate=0 invalid=7"])
    eq(r.code, 1)
    eq(e.run("list").lines, ["A-1 pending EUR 90000000000000000.00",
                             "A-9 pending EUR 89999999999999999.99"])
    eq(e.total(e.st("A-1")), NINE)


@case("c4-default-max-order-unchanged")
def _(e):
    e.cfg()
    r = e.imp(ol("A-1", [(1, 100000000)]), ol("A-2", [(1, 100000001)]),
              ol("A-3", [(E12, E12)]), ol("A-4", [(4294967296, 4294967296)]))
    eq(r.lines, ["A-1 imported", "line 2 invalid", "line 3 invalid", "line 4 invalid",
                 "imported=1 duplicate=0 invalid=3"])


@case("c4-config-limits-raised")
def _(e):
    for key in ("max_order_minor", "max_order_cents", "hold_above"):
        e.cfg(**{key: NINE})
        eq(e.run("list").code, 0, key + " at the limit")
        e.cfg(**{key: NINE + 1})
        r = e.run("list")
        eq([r.code, r.out], [2, ""], key + " above the limit")
    e.cfg(max_order_minor=0)
    eq(e.run("list").code, 2)


@case("c4-hold-with-big-amounts")
def _(e):
    e.cfg(max_order_minor=NINE, hold_above=5 * 10 ** 18, currencies={"KWD": 3, "JPY": 0})
    r = e.imp(ol("A-1", FIVE, cur="KWD"), ol("A-2", [(5000000, E12), (1, 1)], cur="KWD"),
              ol("A-3", [(3000000000, 3000000000)], cur="JPY"))
    eq(r.lines, ["A-1 imported", "A-2 held", "A-3 held", "imported=3 duplicate=0 invalid=0"])
    eq(e.run("list").lines, ["A-1 pending KWD 5000000000000000.000",
                             "A-2 held KWD 5000000000000000.001",
                             "A-3 held JPY 9000000000000000000"])


@case("c4-report-with-totals")
def _(e):
    seed_report(e)
    r = e.run("report")
    eq(r.lines, ["EUR pending 2 3.50", "EUR sent 1 0.05", "EUR confirmed 1 99.00",
                 "EUR rejected 1 3.00", "EUR failed 1 12.34", "EUR cancelled 1 0.07",
                 "EUR total 7 117.96",
                 "USD pending 1 0.01", "USD failed 1 20.00", "USD total 2 20.01",
                 "orders 9"])
    eq(r.code, 0)


@case("c4-report-totals-held-and-decimals")
def _(e):
    e.cfg(currencies={"EUR": 2, "JPY": 0, "KWD": 3, "USD": 2}, hold_above=1000)
    e.seed("A-1", "held", items=((1, 5000),), cur="JPY")
    e.seed("A-2", "pending", items=((1, 250),), cur="JPY")
    e.seed("A-3", "cancelled", items=((1, 7),), cur="JPY")
    e.seed("A-4", "rejected", items=((1, 1001),), cur="KWD", attempts=1)
    e.seed("A-5", "confirmed", items=((1, 4),), cur="KWD", remote_id="r", attempts=1)
    e.seed("A-6", "held", items=((1, 123456),), cur="USD")
    eq(e.run("report").lines, [
        "JPY held 1 5000", "JPY pending 1 250", "JPY cancelled 1 7", "JPY total 3 5257",
        "KWD confirmed 1 0.004", "KWD rejected 1 1.001", "KWD total 2 1.005",
        "USD held 1 1234.56", "USD total 1 1234.56", "orders 6"])
    e.cfg(currencies=["EUR"])
    eq(e.run("--config", "ordq.json", "purge").code, 3, "unconfigured currency")
    e.write(e.path("empty.json"), json.dumps(
        {"api_url": e.api.url, "state_dir": "elsewhere", "currencies": ["EUR", "USD"]}))
    eq(e.run("--config", "empty.json", "report").lines, ["orders 0"])


@case("c4-report-total-does-not-fit")
def _(e):
    e.cfg(max_order_minor=NINE, currencies=["EUR", "USD"])
    e.seed("A-1", "pending", items=FIVE)
    e.seed("A-2", "sent", items=FOUR, remote_id="r", attempts=1)
    e.seed("B-1", "pending", items=((1, 150),), cur="USD")
    eq(e.run("report").lines, [
        "EUR pending 1 50000000000000000.00", "EUR sent 1 40000000000000000.00",
        "EUR total 2 90000000000000000.00", "USD pending 1 1.50", "USD total 1 1.50",
        "orders 3"])
    e.seed("A-3", "cancelled", items=FIVE)
    r = e.run("report")
    eq(r.lines, [
        "EUR pending 1 50000000000000000.00", "EUR sent 1 40000000000000000.00",
        "EUR cancelled 1 50000000000000000.00", "EUR total 3 overflow",
        "USD pending 1 1.50", "USD total 1 1.50", "orders 4"])
    eq(r.code, 0)
    e.seed("A-4", "pending", items=FIVE)
    eq(e.run("report").lines[0], "EUR pending 2 overflow")
    eq(e.run("report").lines[3], "EUR total 4 overflow")


@case("c4-report-total-at-the-edge")
def _(e):
    e.cfg(max_order_minor=NINE)
    e.seed("A-1", "pending", items=((3000000000, 3000000000),))
    e.seed("A-2", "failed", items=((223372, E12), (1, 36854775807)), attempts=3)
    eq(e.run("report").lines, [
        "EUR pending 1 90000000000000000.00", "EUR failed 1 2233720368547758.07",
        "EUR total 2 92233720368547758.07", "orders 2"])
    e.seed("A-3", "cancelled", items=((1, 1),))
    eq(e.run("report").lines[-2:], ["EUR total 3 overflow", "orders 3"])


@case("c4-send-big-amount")
def _(e):
    e.cfg(max_order_minor=NINE, currencies={"KWD": 3})
    e.imp(ol("A-1", [(2999999999, 3000000000), (1, 2999999999)], cur="KWD"))
    eq(e.run("send").lines, ["A-1 sent", "sent=1 rejected=0 failed=0"])
    post = e.api.posts()[0]
    eq([post.body["total_minor"], post.body["decimals"]], [NINE - 1, 3])
    eq(post.body["items"][0], {"sku": "S0", "qty": 2999999999, "unit_minor": 3000000000})
    eq(post.headers.get("idempotency-key"), e.idem("A-1", NINE - 1))
    eq(e.st("A-1")["total_minor"], NINE - 1)
    ok("total: 8999999999999999.999" in e.run("show", "A-1").lines, "show")


@case("c4-state-file-totals-checked")
def _(e):
    e.cfg(max_order_minor=NINE)
    e.seed("A-1", "pending", items=((E12, 5000000),))
    eq(e.run("list").lines, ["A-1 pending EUR 50000000000000000.00"])
    for items, total in ((((4294967296, 4294967296),), 0),
                         (((3037000500, 3037000500),), -9223372036709301616),
                         (((E12 + 1, 1),), E12 + 1),
                         (((5000000, E12), (5000000, E12)), -8446744073709551616)):
        data = e.seed("X-1", "pending", items=items)
        data["total_minor"] = total
        e.write(e.sp("orders", "X-1.json"), json.dumps(data))
        r = e.run("list")
        eq([r.code, r.out], [3, ""], "state file with items %r" % (items,))
    eq(e.run("send").code, 3)
    eq(len(e.api.requests), 0)
