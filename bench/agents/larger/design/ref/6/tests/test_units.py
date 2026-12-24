"""Unit tests. Run from the program directory: python3 -m unittest discover -s tests"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import config
from errors import AppError
import model
import runlog
import util


def make_config(extra=None):
    data = {"api_url": "http://127.0.0.1:1"}
    if extra is not None:
        data.update(extra)
    return config.parse(data)


LINE = '{"id": "A-1", "customer": "acme", "currency": "EUR", "items": [{"sku": "X", "qty": 2, "unit_cents": 505}]}'


class UtilTests(unittest.TestCase):
    def test_format_amount(self):
        self.assertEqual(util.format_amount(0, 2), "0.00")
        self.assertEqual(util.format_amount(5, 2), "0.05")
        self.assertEqual(util.format_amount(1205, 2), "12.05")
        self.assertEqual(util.format_amount(1205, 0), "1205")
        self.assertEqual(util.format_amount(1205, 3), "1.205")
        self.assertEqual(util.format_amount(7, 3), "0.007")
        self.assertEqual(util.format_amount(util.OVERFLOW, 2), "overflow")

    def test_add_checked(self):
        self.assertEqual(util.add_checked(2, 3), 5)
        self.assertEqual(util.add_checked(util.MAX_INT, 0), util.MAX_INT)
        self.assertEqual(util.add_checked(util.MAX_INT, 1), util.OVERFLOW)
        self.assertEqual(util.add_checked(util.OVERFLOW, 1), util.OVERFLOW)

    def test_mul_checked(self):
        self.assertEqual(util.mul_checked(3000000000, 3000000000), 9000000000000000000)
        self.assertEqual(util.mul_checked(4294967296, 4294967296), util.OVERFLOW)
        self.assertEqual(util.mul_checked(0, util.MAX_INT), 0)

    def test_valid_id(self):
        self.assertTrue(util.valid_id("A-1"))
        self.assertFalse(util.valid_id(""))
        self.assertFalse(util.valid_id("a b"))
        self.assertFalse(util.valid_id("x" * 33))

    def test_redact(self):
        self.assertEqual(util.redact("key=abc!", ["abc"]), "key=[redacted]!")
        self.assertEqual(util.redact("nothing", [""]), "nothing")

    def test_key_id(self):
        self.assertEqual(util.key_id("abc"), "ba7816bf8f01")

    def test_sha256(self):
        self.assertEqual(
            util.sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )


class ConfigTests(unittest.TestCase):
    def test_defaults(self):
        loaded = make_config()
        self.assertEqual(loaded.max_attempts, 3)
        self.assertEqual(loaded.currencies, ["EUR"])

    def test_rejects_unknown_key(self):
        with self.assertRaises(AppError):
            make_config({"colour": "red"})

    def test_rejects_out_of_range(self):
        with self.assertRaises(AppError):
            make_config({"max_attempts": 0})
        with self.assertRaises(AppError):
            make_config({"currencies": ["eur"]})


class ModelTests(unittest.TestCase):
    def test_parse_line(self):
        parsed = model.parse_line(LINE, make_config())
        self.assertEqual(parsed.error, "")
        self.assertEqual(parsed.order.total, 1010)
        self.assertEqual(parsed.order.state, model.PENDING)

    def test_parse_line_rejects(self):
        loaded = make_config({"max_order_cents": 1000})
        self.assertIsNone(model.parse_line(LINE, loaded).order)
        self.assertIsNone(model.parse_line("{", make_config()).order)
        self.assertIsNone(model.parse_line(LINE.replace("EUR", "USD"), make_config()).order)
        self.assertIsNone(model.parse_line(LINE.replace("2,", "0,"), make_config()).order)

    def test_hold_above(self):
        loaded = make_config({"hold_above": 1009})
        self.assertEqual(model.parse_line(LINE, loaded).order.state, model.HELD)
        loaded = make_config({"hold_above": 1010})
        self.assertEqual(model.parse_line(LINE, loaded).order.state, model.PENDING)

    def test_state_round_trip(self):
        loaded = make_config()
        order = model.parse_line(LINE, loaded).order
        again = model.from_state(model.to_state(order), "A-1", loaded)
        self.assertEqual(again.total, order.total)
        self.assertEqual(again.items[0].sku, "X")

    def test_state_total_must_match(self):
        loaded = make_config()
        data = model.to_state(model.parse_line(LINE, loaded).order)
        data["total_minor"] = 1
        with self.assertRaises(AppError):
            model.from_state(data, "A-1", loaded)

    def test_old_state_format(self):
        loaded = make_config()
        old = {"id": "A-1", "state": "sent", "customer": "acme", "currency": "EUR",
               "items": [{"sku": "X", "qty": 2, "unit_cents": 505}], "total_cents": 1010,
               "attempts": 1, "remote_id": "r", "reason": ""}
        order = model.from_state(old, "A-1", loaded)
        self.assertEqual(order.total, 1010)
        self.assertEqual(model.to_state(order)["total_minor"], 1010)

    def test_idempotency_key(self):
        order = model.parse_line(LINE, make_config()).order
        self.assertEqual(model.idempotency_key(order), util.sha256_hex("A-1:1010"))


class RunTests(unittest.TestCase):
    def test_stop_after(self):
        loaded = make_config({"stop_after": 2})
        run = runlog.Run(runlog.SEND, "abc")
        self.assertFalse(runlog.note(run, loaded, "A", "failed", "failed", True))
        self.assertFalse(runlog.note(run, loaded, "B", "sent", "sent", False))
        self.assertFalse(runlog.note(run, loaded, "C", "failed", "failed", True))
        self.assertTrue(runlog.note(run, loaded, "D", "failed", "failed", True))
        self.assertEqual(runlog.summary(run), "sent=1 rejected=0 failed=3")
        self.assertEqual(run.outcome, runlog.STOPPED)


if __name__ == "__main__":
    unittest.main()
