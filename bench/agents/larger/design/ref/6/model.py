"""Orders: states, validation of input lines and state files, API body."""

import json

from errors import state_error
from util import OVERFLOW, add_checked, is_int, mul_checked, sha256_hex, valid_id

HELD = "held"
PENDING = "pending"
SENT = "sent"
CONFIRMED = "confirmed"
REJECTED = "rejected"
FAILED = "failed"
CANCELLED = "cancelled"

STATES = [HELD, PENDING, SENT, CONFIRMED, REJECTED, FAILED, CANCELLED]
FINAL_STATES = [CONFIRMED, REJECTED, CANCELLED]
CANCELLABLE_STATES = [HELD, PENDING, FAILED]

STATE_VERSION = 2
MAX_ITEMS = 100
MAX_QTY = 1000000000000
MAX_UNIT = 1000000000000


class Item:
    def __init__(self, sku, qty, unit):
        self.sku = sku
        self.qty = qty
        self.unit = unit


class Order:
    def __init__(self):
        self.id = ""
        self.state = PENDING
        self.customer = ""
        self.currency = ""
        self.items = []
        self.total = 0
        self.attempts = 0
        self.remote_id = ""
        self.reason = ""
        self.receipt = ""


class Parsed:
    """Result of reading one import line: an order, or an error text."""

    def __init__(self, order, error):
        self.order = order
        self.error = error


def items_total(items):
    """Sum of qty x unit price, or OVERFLOW when it does not fit in 64 bits."""
    total = 0
    for item in items:
        total = add_checked(total, mul_checked(item.qty, item.unit))
    return total


def _unit_of(entry, names):
    """The unit price under one of the given names; None unless exactly one is there."""
    found = []
    for name in names:
        if name in entry:
            found.append(entry[name])
    if len(found) != 1:
        return None
    return found[0]


def _parse_items(raw, unit_names):
    """Returns (items, error); error is '' when the items are valid."""
    if not isinstance(raw, list) or len(raw) < 1 or len(raw) > MAX_ITEMS:
        return [], "items must be a list of 1 to " + str(MAX_ITEMS) + " entries"
    items = []
    for entry in raw:
        if not isinstance(entry, dict):
            return [], "an item is not an object"
        sku = entry.get("sku")
        qty = entry.get("qty")
        unit = _unit_of(entry, unit_names)
        if not isinstance(sku, str) or sku == "":
            return [], "an item has no sku"
        if not is_int(qty) or qty < 1 or qty > MAX_QTY:
            return [], "qty of " + sku + " is out of range"
        if not is_int(unit) or unit < 0 or unit > MAX_UNIT:
            return [], "unit price of " + sku + " is missing or out of range"
        items.append(Item(sku, qty, unit))
    return items, ""


def parse_line(text, config):
    """Validate one line of an import file."""
    try:
        data = json.loads(text)
    except ValueError:
        return Parsed(None, "not valid JSON")
    if not isinstance(data, dict):
        return Parsed(None, "not a JSON object")
    order = Order()
    order_id = data.get("id")
    if not isinstance(order_id, str) or not valid_id(order_id):
        return Parsed(None, "missing or malformed id")
    order.id = order_id
    customer = data.get("customer")
    if not isinstance(customer, str) or customer == "":
        return Parsed(None, "missing customer")
    order.customer = customer
    currency = data.get("currency")
    if not isinstance(currency, str) or currency not in config.currencies:
        return Parsed(None, "currency is not configured")
    order.currency = currency
    items, error = _parse_items(data.get("items"), ["unit_minor", "unit_cents"])
    if error != "":
        return Parsed(None, error)
    order.items = items
    order.total = items_total(items)
    if order.total == OVERFLOW or order.total > config.max_order:
        return Parsed(None, "total is above max_order_minor")
    if config.hold_above >= 0 and order.total > config.hold_above:
        order.state = HELD
    return Parsed(order, "")


def to_state(order):
    """The JSON value stored in the order's state file."""
    items = []
    for item in order.items:
        items.append({"sku": item.sku, "qty": item.qty, "unit_minor": item.unit})
    return {
        "v": STATE_VERSION,
        "id": order.id,
        "state": order.state,
        "customer": order.customer,
        "currency": order.currency,
        "items": items,
        "total_minor": order.total,
        "attempts": order.attempts,
        "remote_id": order.remote_id,
        "reason": order.reason,
        "receipt": order.receipt,
    }


def _field(data, key, name):
    if key not in data:
        raise state_error(name + " has no " + key)
    return data[key]


def _text_field(data, key, name):
    value = _field(data, key, name)
    if not isinstance(value, str):
        raise state_error(key + " in " + name + " is not a string")
    return value


def from_state(data, expected_id, config):
    """Check the decoded content of a state file and build the order."""
    name = expected_id + ".json"
    if not isinstance(data, dict):
        raise state_error(name + " is not a JSON object")
    # Files without "v" were written before amounts were renamed to minor units.
    unit_name = "unit_cents"
    total_name = "total_cents"
    if "v" in data:
        if data["v"] != STATE_VERSION:
            raise state_error(name + " has an unknown format version")
        unit_name = "unit_minor"
        total_name = "total_minor"
    order = Order()
    order.id = _text_field(data, "id", name)
    if order.id != expected_id or not valid_id(order.id):
        raise state_error(name + " holds a different id")
    order.state = _text_field(data, "state", name)
    if order.state not in STATES:
        raise state_error(name + " has an unknown state")
    order.customer = _text_field(data, "customer", name)
    order.currency = _text_field(data, "currency", name)
    if order.currency not in config.currencies:
        raise state_error(name + " has a currency that is not configured")
    items, error = _parse_items(_field(data, "items", name), [unit_name])
    if error != "":
        raise state_error(name + ": " + error)
    order.items = items
    order.total = _field(data, total_name, name)
    if not is_int(order.total) or order.total < 0 or order.total != items_total(items):
        raise state_error(name + " has a total that is not the sum of its items")
    order.attempts = _field(data, "attempts", name)
    if not is_int(order.attempts) or order.attempts < 0:
        raise state_error(name + " has a bad attempts count")
    order.remote_id = _text_field(data, "remote_id", name)
    order.reason = _text_field(data, "reason", name)
    # Files written before receipts existed have no such field.
    if "receipt" in data:
        order.receipt = _text_field(data, "receipt", name)
    return order


def api_body(order, config):
    items = []
    for item in order.items:
        items.append({"sku": item.sku, "qty": item.qty, "unit_minor": item.unit})
    return {
        "id": order.id,
        "customer": order.customer,
        "currency": order.currency,
        "decimals": config.decimals[order.currency],
        "total_minor": order.total,
        "items": items,
    }


def idempotency_key(order):
    return sha256_hex(order.id + ":" + str(order.total))


def find(orders, order_id):
    for order in orders:
        if order.id == order_id:
            return order
    return None
