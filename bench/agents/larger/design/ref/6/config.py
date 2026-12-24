"""Loading and validating the configuration file."""

import json

from errors import config_error
from util import is_int

DEFAULT_PATH = "ordq.json"
MAX_ORDER_LIMIT = 9000000000000000000
HOLD_OFF = -1
DEFAULT_DECIMALS = 2
MAX_DECIMALS = 3

KNOWN_KEYS = [
    "api_url", "state_dir", "max_attempts", "retry_wait_ms", "timeout_ms",
    "max_order_cents", "max_order_minor", "currencies", "hold_above", "stop_after", "batch_size",
]


class Config:
    def __init__(self):
        self.api_url = ""
        self.state_dir = "state"
        self.max_attempts = 3
        self.retry_wait_ms = 500
        self.timeout_ms = 5000
        self.max_order = 100000000
        self.currencies = ["EUR"]
        self.decimals = {"EUR": DEFAULT_DECIMALS}
        self.hold_above = HOLD_OFF
        self.stop_after = 0
        self.batch_size = 1


def _text(data, key, default):
    if key not in data:
        return default
    value = data[key]
    if not isinstance(value, str) or value == "":
        raise config_error(key + " must be a non-empty string")
    return value


def _number(data, key, default, low, high):
    if key not in data:
        return default
    value = data[key]
    if not is_int(value) or value < low or value > high:
        raise config_error(key + " must be from " + str(low) + " to " + str(high))
    return value


def valid_currency_code(code):
    if not isinstance(code, str) or len(code) != 3:
        return False
    for char in code:
        if char < "A" or char > "Z":
            return False
    return True


def _currencies(data, config):
    """Fill config.currencies and config.decimals from a list or a map."""
    if "currencies" not in data:
        return
    value = data["currencies"]
    if not isinstance(value, (list, dict)) or len(value) == 0:
        raise config_error("currencies must be a non-empty list or object")
    config.currencies = []
    config.decimals = {}
    for code in value:
        if not valid_currency_code(code):
            raise config_error("currency codes are three capital letters")
        if code in config.currencies:
            raise config_error("currency " + code + " is listed twice")
        decimals = DEFAULT_DECIMALS
        if isinstance(value, dict):
            decimals = value[code]
            if not is_int(decimals) or decimals < 0 or decimals > MAX_DECIMALS:
                raise config_error("decimals of " + code + " must be from 0 to 3")
        config.currencies.append(code)
        config.decimals[code] = decimals


def parse(data):
    """Build a Config from the decoded JSON value of the config file."""
    if not isinstance(data, dict):
        raise config_error("the file must contain a JSON object")
    for key in sorted(data):
        if key not in KNOWN_KEYS:
            raise config_error("unknown key " + key)
    config = Config()
    config.api_url = _text(data, "api_url", "")
    if config.api_url == "":
        raise config_error("api_url is required")
    config.state_dir = _text(data, "state_dir", config.state_dir)
    config.max_attempts = _number(data, "max_attempts", config.max_attempts, 1, 10)
    config.retry_wait_ms = _number(data, "retry_wait_ms", config.retry_wait_ms, 0, 60000)
    config.timeout_ms = _number(data, "timeout_ms", config.timeout_ms, 100, 60000)
    if "max_order_cents" in data and "max_order_minor" in data:
        raise config_error("max_order_cents is the old name of max_order_minor")
    limit = _number(data, "max_order_cents", config.max_order, 1, MAX_ORDER_LIMIT)
    config.max_order = _number(data, "max_order_minor", limit, 1, MAX_ORDER_LIMIT)
    _currencies(data, config)
    config.hold_above = _number(data, "hold_above", HOLD_OFF, 0, MAX_ORDER_LIMIT)
    config.stop_after = _number(data, "stop_after", 0, 0, 100)
    config.batch_size = _number(data, "batch_size", 1, 1, 50)
    return config


def load(path):
    try:
        with open(path, "r", encoding="utf-8") as handle:
            text = handle.read()
    except OSError:
        raise config_error("cannot read " + path)
    try:
        data = json.loads(text)
    except ValueError:
        raise config_error(path + " is not valid JSON")
    return parse(data)
