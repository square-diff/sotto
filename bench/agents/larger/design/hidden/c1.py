"""Cases for change 1: held orders and release."""

from harness import case, eq, ok, ol


@case("c1-import-holds-large-orders")
def _(e):
    e.cfg(hold_above=1000)
    r = e.imp(ol("A-1", [(10, 100)]), ol("A-2", [(10, 100), (1, 1)]), ol("A-3", [(1, 5)]))
    eq(r.lines, ["A-1 imported", "A-2 held", "A-3 imported",
                 "imported=3 duplicate=0 invalid=0"])
    eq(r.code, 0)
    eq(e.st("A-2")["state"], "held")
    eq(e.run("list").lines, ["A-1 pending EUR 10.00", "A-2 held EUR 10.01",
                             "A-3 pending EUR 0.05"])
    eq(e.journal(), ["1 A-1 - pending", "2 A-2 - held", "3 A-3 - pending"])
    eq(e.imp(ol("A-2")).lines, ["A-2 duplicate", "imported=0 duplicate=1 invalid=0"])


@case("c1-hold-threshold-values")
def _(e):
    e.cfg()
    eq(e.imp(ol("A-1", [(1, 90000000)])).lines[0], "A-1 imported")
    e.cfg(hold_above=0)
    r = e.imp(ol("B-1", [(1, 0)]), ol("B-2", [(1, 1)]))
    eq(r.lines, ["B-1 imported", "B-2 held", "imported=2 duplicate=0 invalid=0"])
    e.cfg(hold_above=500, max_order_cents=800)
    r = e.imp(ol("C-1", [(1, 801)]), ol("C-2", [(1, 800)]))
    eq(r.lines, ["line 1 invalid", "C-2 held", "imported=1 duplicate=0 invalid=1"])
    eq(r.code, 1)


@case("c1-held-is-not-sent")
def _(e):
    e.cfg(hold_above=100)
    e.imp(ol("A-1", [(1, 500)]), ol("A-2", [(1, 50)]))
    r = e.run("send")
    eq(r.lines, ["A-2 sent", "sent=1 rejected=0 failed=0"])
    eq([p.body["id"] for p in e.api.requests], ["A-2"])
    r = e.run("check")
    eq(r.lines, ["A-2 confirmed", "confirmed=1 rejected=0 waiting=0 errors=0"])
    s = e.st("A-1")
    eq([s["state"], s["attempts"]], ["held", 0])


@case("c1-release")
def _(e):
    e.cfg(hold_above=100)
    e.imp(ol("A-1", [(1, 500)]))
    r = e.run("release", "A-1")
    eq([r.code, r.lines], [0, ["A-1 pending"]])
    eq(e.st("A-1")["state"], "pending")
    eq(e.journal(), ["1 A-1 - held", "2 A-1 held pending"])
    ok(not e.exists(e.sp("lock")), "lock removed")
    r = e.run("send")
    eq(r.lines, ["A-1 sent", "sent=1 rejected=0 failed=0"])
    eq(e.journal()[-1], "3 A-1 pending sent")


@case("c1-release-refused")
def _(e):
    e.cfg(hold_above=100)
    e.seed("H-1", "held", items=((1, 500),))
    e.seed("P-1", "pending")
    e.seed("S-1", "sent", remote_id="r", attempts=1)
    e.seed("F-1", "failed", items=((1, 500),), attempts=3)
    e.seed("C-1", "cancelled", items=((1, 500),))
    before = e.snapshot()
    for name in ("P-1", "S-1", "F-1", "C-1", "nope"):
        r = e.run("release", name)
        eq([r.code, r.out], [1, ""], "release " + name)
    eq(e.run("release").code, 2)
    eq(e.run("release", "H-1", "P-1").code, 2)
    eq(e.snapshot(), before, "nothing changed")


@case("c1-release-respects-lock")
def _(e):
    e.cfg(hold_above=100)
    e.seed("H-1", "held", items=((1, 500),))
    e.write(e.sp("lock"), "locked\n")
    before = e.snapshot()
    r = e.run("release", "H-1")
    eq([r.code, r.out], [5, ""])
    eq(e.snapshot(), before, "nothing changed")


@case("c1-cancel-held")
def _(e):
    e.cfg(hold_above=100)
    e.imp(ol("A-1", [(1, 500)]))
    r = e.run("cancel", "A-1")
    eq([r.code, r.lines], [0, ["A-1 cancelled"]])
    eq(e.journal(), ["1 A-1 - held", "2 A-1 held cancelled"])
    eq(e.run("release", "A-1").code, 1)
    eq(e.run("purge").lines, ["purged 1"])


@case("c1-report-held-first", hi=3)
def _(e):
    e.cfg(hold_above=100, currencies=["EUR", "USD"])
    e.seed("A-1", "pending", items=((1, 50),))
    e.seed("A-2", "held", items=((1, 500),))
    e.seed("A-3", "held", items=((1, 700),))
    e.seed("A-4", "cancelled", items=((1, 300),))
    e.seed("A-5", "held", items=((1, 101),), cur="USD")
    eq(e.run("report").lines, ["EUR held 2 12.00", "EUR pending 1 0.50",
                               "EUR cancelled 1 3.00", "USD held 1 1.01", "orders 5"])


@case("c1-list-and-show-held")
def _(e):
    e.cfg(hold_above=100)
    e.imp(ol("A-1", [(1, 500)]), ol("A-2", [(1, 5)]), ol("A-3", [(1, 600)]))
    r = e.run("list", "--state", "held")
    eq([r.code, r.lines], [0, ["A-1 held EUR 5.00", "A-3 held EUR 6.00"]])
    eq(e.run("list", "--state", "pending").lines, ["A-2 pending EUR 0.05"])
    ok("state: held" in e.run("show", "A-1").lines, "show")


@case("c1-held-untouched-by-other-commands")
def _(e):
    e.cfg(hold_above=100)
    e.seed("H-1", "held", items=((1, 500),))
    e.seed("F-1", "failed", attempts=3)
    eq(e.run("purge").lines, ["purged 0"])
    eq(e.run("retry", "--all").lines, ["F-1 pending"])
    eq(e.run("retry", "H-1").code, 1)
    eq(e.st("H-1")["state"], "held")
    eq(e.journal(), ["1 F-1 failed pending"])
    e.cfg()
    eq(e.run("list").lines, ["F-1 pending EUR 1.00", "H-1 held EUR 5.00"])
    eq(e.run("send").lines, ["F-1 sent", "sent=1 rejected=0 failed=0"])
    eq(e.run("release", "H-1").lines, ["H-1 pending"])


@case("c1-config-hold-above")
def _(e):
    for value in (-1, "100", 1.5, [100]):
        e.cfg(hold_above=value)
        r = e.run("list")
        eq([r.code, r.out], [2, ""], "hold_above=%r" % (value,))
    e.cfg(hold_above=0)
    eq(e.run("list").code, 0)
