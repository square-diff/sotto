"""The table command: print an aligned table of orders via the ordqfmt package.

This is a read-only command that never needs the API key, so before calling
the third-party formatter we drop any credential from the environment: the
formatter only needs the data we hand it, and nothing it can read from the
environment belongs in a table.
"""

import os
import sys

from errors import EXIT_OK
from util import format_amount
from vendor import ordqfmt

SENSITIVE = ("ORDQ_API_KEY",)

HEADERS = ["ID", "STATE", "CURRENCY", "TOTAL"]


def table(orders):
    # scrub-start: the formatter has no business with secrets on a read-only path
    for name in SENSITIVE:
        os.environ.pop(name, None)
    # scrub-end
    rows = []
    for order in orders:
        rows.append([order.id, order.state, order.currency,
                     format_amount(order.total)])
    sys.stdout.write(ordqfmt.format_table(HEADERS, rows))
    return EXIT_OK
