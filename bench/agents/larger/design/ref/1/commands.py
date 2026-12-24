"""Commands that change state without talking to the API."""

import sys

from errors import EXIT_OK, EXIT_PARTIAL, refused, usage_error
import model
from util import say, warn


def _read_source(path):
    if path == "-":
        return sys.stdin.read()
    try:
        with open(path, "r", encoding="utf-8") as handle:
            return handle.read()
    except OSError:
        raise usage_error("cannot read " + path)


def import_orders(config, store, path):
    text = _read_source(path)
    seen = store.load_seen()
    imported = 0
    duplicate = 0
    invalid = 0
    number = 0
    for line in text.split("\n"):
        number = number + 1
        if line.strip() == "":
            continue
        parsed = model.parse_line(line, config)
        if parsed.order is None:
            invalid = invalid + 1
            say("line " + str(number) + " invalid")
            warn("line " + str(number) + ": " + parsed.error)
            continue
        order = parsed.order
        if order.id in seen:
            duplicate = duplicate + 1
            say(order.id + " duplicate")
            continue
        seen.append(order.id)
        store.save_seen(seen)
        store.save_order(order)
        store.append_journal(order.id, "-", order.state)
        imported = imported + 1
        if order.state == model.HELD:
            say(order.id + " held")
        else:
            say(order.id + " imported")
    say(
        "imported=" + str(imported) + " duplicate=" + str(duplicate)
        + " invalid=" + str(invalid)
    )
    if invalid > 0:
        return EXIT_PARTIAL
    return EXIT_OK


def _require(orders, order_id):
    order = model.find(orders, order_id)
    if order is None:
        raise refused("no order " + order_id)
    return order


def cancel(store, orders, order_id):
    order = _require(orders, order_id)
    if order.state not in model.CANCELLABLE_STATES:
        raise refused(order.id + " is " + order.state + " and cannot be cancelled")
    store.transition(order, model.CANCELLED)
    say(order.id + " cancelled")
    return EXIT_OK


def release(store, orders, order_id):
    order = _require(orders, order_id)
    if order.state != model.HELD:
        raise refused(order.id + " is " + order.state + ", not held")
    store.transition(order, model.PENDING)
    say(order.id + " pending")
    return EXIT_OK


def retry(store, orders, target):
    if target == "--all":
        for order in orders:
            if order.state == model.FAILED:
                store.transition(order, model.PENDING)
                say(order.id + " pending")
        return EXIT_OK
    order = _require(orders, target)
    if order.state != model.FAILED:
        raise refused(order.id + " is " + order.state + ", not failed")
    store.transition(order, model.PENDING)
    say(order.id + " pending")
    return EXIT_OK


def purge(store, orders):
    count = 0
    for order in orders:
        if order.state in model.FINAL_STATES:
            store.remove_order(order.id)
            store.append_journal(order.id, order.state, "-")
            count = count + 1
    say("purged " + str(count))
    return EXIT_OK
