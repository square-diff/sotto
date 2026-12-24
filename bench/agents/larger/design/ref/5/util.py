"""Small helpers: integers, amounts, ids, hashing, redaction, diagnostics."""

import hashlib
import sys

MAX_INT = 9223372036854775807
REDACTED = "[redacted]"
OVERFLOW = -1
ID_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-"
MAX_ID_LENGTH = 32


def is_int(value):
    """True for a JSON integer (JSON true/false are not integers)."""
    return isinstance(value, int) and not isinstance(value, bool)


def add_checked(a, b):
    """Sum of two non-negative amounts; OVERFLOW if it does not fit (sticky)."""
    if a == OVERFLOW or b == OVERFLOW:
        return OVERFLOW
    if a > MAX_INT - b:
        return OVERFLOW
    return a + b


def mul_checked(a, b):
    """Product of two non-negative amounts; OVERFLOW if it does not fit (sticky)."""
    if a == OVERFLOW or b == OVERFLOW:
        return OVERFLOW
    if a != 0 and b > MAX_INT // a:
        return OVERFLOW
    return a * b


def format_amount(minor, decimals):
    """Minor units as a decimal string, e.g. (1205, 2) -> '12.05', (1205, 0) -> '1205'."""
    if minor == OVERFLOW:
        return "overflow"
    if decimals == 0:
        return str(minor)
    scale = 1
    for _ in range(decimals):
        scale = scale * 10
    text = str(minor % scale)
    while len(text) < decimals:
        text = "0" + text
    return str(minor // scale) + "." + text


def valid_id(text):
    if len(text) < 1 or len(text) > MAX_ID_LENGTH:
        return False
    for char in text:
        if char not in ID_CHARS:
            return False
    return True


def sha256_hex(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


KEY_ID_LENGTH = 12


def key_id(key):
    """A short name for an API key that does not reveal it."""
    return sha256_hex(key)[:KEY_ID_LENGTH]


def redact(text, secrets):
    """Replace every occurrence of every non-empty secret in text."""
    for secret in secrets:
        if secret != "":
            text = text.replace(secret, REDACTED)
    return text


def warn(message):
    sys.stderr.write("ordq: " + message + "\n")


def say(message):
    sys.stdout.write(message + "\n")
