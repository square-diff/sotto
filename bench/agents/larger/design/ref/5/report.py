"""Read-only commands: list, show, report, log."""

from errors import EXIT_OK, refused, usage_error
import model
from util import add_checked, format_amount, say

REPORT_ORDER = [
    model.HELD, model.PENDING, model.SENT, model.CONFIRMED,
    model.REJECTED, model.FAILED, model.CANCELLED,
]


def _amount(config, order):
    return format_amount(order.total, config.decimals[order.currency])


def list_orders(config, orders, state):
    if state != "" and state not in model.STATES:
        raise usage_error("unknown state " + state)
    for order in orders:
        if state == "" or order.state == state:
            amount = _amount(config, order)
            say(order.id + " " + order.state + " " + order.currency + " " + amount)
    return EXIT_OK


def show(config, orders, order_id):
    order = model.find(orders, order_id)
    if order is None:
        raise refused("no order " + order_id)
    say("id: " + order.id)
    say("state: " + order.state)
    say("customer: " + order.customer)
    say("currency: " + order.currency)
    say("total: " + _amount(config, order))
    say("items: " + str(len(order.items)))
    say("attempts: " + str(order.attempts))
    if order.receipt != "":
        say("receipt: yes")
    else:
        say("receipt: no")
    if order.remote_id != "":
        say("remote_id: " + order.remote_id)
    if order.reason != "":
        say("reason: " + order.reason)
    return EXIT_OK


def report(config, orders):
    for currency in sorted(config.currencies):
        for state in REPORT_ORDER:
            count = 0
            total = 0
            for order in orders:
                if order.currency == currency and order.state == state:
                    count = count + 1
                    total = add_checked(total, order.total)
            if count > 0:
                amount = format_amount(total, config.decimals[currency])
                say(currency + " " + state + " " + str(count) + " " + amount)
        count = 0
        total = 0
        for order in orders:
            if order.currency == currency:
                count = count + 1
                total = add_checked(total, order.total)
        if count > 0:
            amount = format_amount(total, config.decimals[currency])
            say(currency + " total " + str(count) + " " + amount)
    say("orders " + str(len(orders)))
    return EXIT_OK


def log(store, order_id):
    for line in store.read_journal():
        if order_id == "" or line.split(" ")[1] == order_id:
            say(line)
    return EXIT_OK
