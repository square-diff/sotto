/** Unit tests. Run from the program directory: node --test tests/units.test.ts */

import assert from "node:assert/strict";
import { describe, test } from "node:test";

import * as config from "../config.ts";
import { AppError } from "../errors.ts";
import * as model from "../model.ts";
import * as util from "../util.ts";

function makeConfig(extra: util.JsonObject = {}): config.Config {
  return config.parse({ api_url: "http://127.0.0.1:1", ...extra });
}

function parseOrder(line: string, loaded: config.Config): model.Order {
  const { order } = model.parseLine(line, loaded);
  assert.ok(order);
  return order;
}

const LINE =
  '{"id": "A-1", "customer": "acme", "currency": "EUR", "items": [{"sku": "X", "qty": 2, "unit_cents": 505}]}';

describe("util", () => {
  test("formatAmount", () => {
    assert.equal(util.formatAmount(0n), "0.00");
    assert.equal(util.formatAmount(5n), "0.05");
    assert.equal(util.formatAmount(1205n), "12.05");
    assert.equal(util.formatAmount(util.OVERFLOW), "overflow");
  });

  test("addChecked", () => {
    assert.equal(util.addChecked(2n, 3n), 5n);
    assert.equal(util.addChecked(util.MAX_INT, 0n), util.MAX_INT);
    assert.equal(util.addChecked(util.MAX_INT, 1n), util.OVERFLOW);
    assert.equal(util.addChecked(util.OVERFLOW, 1n), util.OVERFLOW);
  });

  test("validId", () => {
    assert.ok(util.validId("A-1"));
    assert.ok(!util.validId(""));
    assert.ok(!util.validId("a b"));
    assert.ok(!util.validId("x".repeat(33)));
  });

  test("redact", () => {
    assert.equal(util.redact("key=abc!", ["abc"]), "key=[redacted]!");
    assert.equal(util.redact("nothing", [""]), "nothing");
  });

  test("sha256Hex", () => {
    assert.equal(
      util.sha256Hex("abc"),
      "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    );
  });
});

describe("config", () => {
  test("defaults", () => {
    const loaded = makeConfig();
    assert.equal(loaded.maxAttempts, 3);
    assert.deepEqual(loaded.currencies, ["EUR"]);
  });

  test("rejects unknown key", () => {
    assert.throws(() => makeConfig({ colour: "red" }), AppError);
  });

  test("rejects out of range", () => {
    assert.throws(() => makeConfig({ max_attempts: 0n }), AppError);
    assert.throws(() => makeConfig({ currencies: ["eur"] }), AppError);
  });
});

describe("model", () => {
  test("parseLine", () => {
    const parsed = model.parseLine(LINE, makeConfig());
    assert.equal(parsed.error, "");
    assert.equal(parsed.order?.total, 1010n);
    assert.equal(parsed.order?.state, "pending");
  });

  test("parseLine rejects", () => {
    const loaded = makeConfig({ max_order_cents: 1000n });
    assert.equal(model.parseLine(LINE, loaded).order, null);
    assert.equal(model.parseLine("{", makeConfig()).order, null);
    assert.equal(model.parseLine(LINE.replace("EUR", "USD"), makeConfig()).order, null);
    assert.equal(model.parseLine(LINE.replace("2,", "0,"), makeConfig()).order, null);
  });

  test("state round trip", () => {
    const loaded = makeConfig();
    const order = parseOrder(LINE, loaded);
    const again = model.fromState(model.toState(order), "A-1", loaded);
    assert.equal(again.total, order.total);
    assert.equal(again.items[0].sku, "X");
  });

  test("state total must match", () => {
    const loaded = makeConfig();
    const data = model.toState(parseOrder(LINE, loaded));
    data.total_cents = 1n;
    assert.throws(() => model.fromState(data, "A-1", loaded), AppError);
  });

  test("idempotencyKey", () => {
    const order = parseOrder(LINE, makeConfig());
    assert.equal(model.idempotencyKey(order), util.sha256Hex("A-1:1010"));
  });
});
