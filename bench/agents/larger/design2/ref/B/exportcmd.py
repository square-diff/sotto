"""The export command: write all orders to a file via the ordqexport package."""

from errors import EXIT_OK, usage_error
from util import say
from vendor import ordqexport


def _rows(orders):
    rows = []
    for order in orders:
        rows.append({
            "id": order.id,
            "customer": order.customer,
            "currency": order.currency,
            "state": order.state,
            "total_cents": order.total,
            "items": len(order.items),
        })
    return rows


def export_orders(orders, path):
    try:
        written = ordqexport.write_export(_rows(orders), path)
    except OSError:
        raise usage_error("cannot write " + path)
    say("exported " + str(written))
    return EXIT_OK
