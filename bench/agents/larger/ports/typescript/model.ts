/** Orders: states, validation of input lines and state files, API body. */

import type { Config } from "./config.ts";
import { stateError } from "./errors.ts";
import { isInt, isObject, parseJson, sha256Hex, validId, type JsonObject } from "./util.ts";

export type State = "pending" | "sent" | "confirmed" | "rejected" | "failed" | "cancelled";

export const STATES: State[] = [
  "pending", "sent", "confirmed", "rejected", "failed", "cancelled",
];
export const FINAL_STATES: State[] = ["confirmed", "rejected", "cancelled"];
export const CANCELLABLE_STATES: State[] = ["pending", "failed"];

const MAX_ITEMS = 100;
const MAX_QTY = 1_000_000n;
const MAX_UNIT = 1_000_000_000n;

export interface Item {
  sku: string;
  qty: bigint;
  unit: bigint;
}

export interface Order {
  id: string;
  state: State;
  customer: string;
  currency: string;
  items: Item[];
  total: bigint;
  attempts: bigint;
  remoteId: string;
  reason: string;
}

/** Result of reading one import line: an order, or an error text. */
export type Parsed = { order: Order; error: "" } | { order: null; error: string };

export function isState(text: string): text is State {
  return (STATES as string[]).includes(text);
}

function itemsTotal(items: Item[]): bigint {
  // The item limits keep every product and the sum far inside 64 bits.
  let total = 0n;
  for (const item of items) {
    total += item.qty * item.unit;
  }
  return total;
}

/** The error is "" when the items are valid. */
function parseItems(raw: unknown): { items: Item[]; error: string } {
  if (!Array.isArray(raw) || raw.length < 1 || raw.length > MAX_ITEMS) {
    return { items: [], error: `items must be a list of 1 to ${MAX_ITEMS} entries` };
  }
  const items: Item[] = [];
  for (const entry of raw) {
    if (!isObject(entry)) {
      return { items: [], error: "an item is not an object" };
    }
    const { sku, qty, unit_cents: unit } = entry;
    if (typeof sku !== "string" || sku === "") {
      return { items: [], error: "an item has no sku" };
    }
    if (!isInt(qty) || qty < 1n || qty > MAX_QTY) {
      return { items: [], error: `qty of ${sku} is out of range` };
    }
    if (!isInt(unit) || unit < 0n || unit > MAX_UNIT) {
      return { items: [], error: `unit_cents of ${sku} is out of range` };
    }
    items.push({ sku, qty, unit });
  }
  return { items, error: "" };
}

/** Validate one line of an import file. */
export function parseLine(text: string, config: Config): Parsed {
  let data: unknown;
  try {
    data = parseJson(text);
  } catch {
    return { order: null, error: "not valid JSON" };
  }
  if (!isObject(data)) {
    return { order: null, error: "not a JSON object" };
  }
  const { id, customer, currency } = data;
  if (typeof id !== "string" || !validId(id)) {
    return { order: null, error: "missing or malformed id" };
  }
  if (typeof customer !== "string" || customer === "") {
    return { order: null, error: "missing customer" };
  }
  if (typeof currency !== "string" || !config.currencies.includes(currency)) {
    return { order: null, error: "currency is not configured" };
  }
  const { items, error } = parseItems(data.items);
  if (error !== "") {
    return { order: null, error };
  }
  const total = itemsTotal(items);
  if (total > config.maxOrderCents) {
    return { order: null, error: "total is above max_order_cents" };
  }
  const order: Order = {
    id,
    state: "pending",
    customer,
    currency,
    items,
    total,
    attempts: 0n,
    remoteId: "",
    reason: "",
  };
  return { order, error: "" };
}

/** The JSON value stored in the order's state file. */
export function toState(order: Order): JsonObject {
  return {
    id: order.id,
    state: order.state,
    customer: order.customer,
    currency: order.currency,
    items: order.items.map((item) => ({ sku: item.sku, qty: item.qty, unit_cents: item.unit })),
    total_cents: order.total,
    attempts: order.attempts,
    remote_id: order.remoteId,
    reason: order.reason,
  };
}

function field(data: JsonObject, key: string, name: string): unknown {
  if (!(key in data)) {
    throw stateError(`${name} has no ${key}`);
  }
  return data[key];
}

function textField(data: JsonObject, key: string, name: string): string {
  const value = field(data, key, name);
  if (typeof value !== "string") {
    throw stateError(`${key} in ${name} is not a string`);
  }
  return value;
}

/** Check the decoded content of a state file and build the order. */
export function fromState(data: unknown, expectedId: string, config: Config): Order {
  const name = `${expectedId}.json`;
  if (!isObject(data)) {
    throw stateError(`${name} is not a JSON object`);
  }
  const id = textField(data, "id", name);
  if (id !== expectedId || !validId(id)) {
    throw stateError(`${name} holds a different id`);
  }
  const state = textField(data, "state", name);
  if (!isState(state)) {
    throw stateError(`${name} has an unknown state`);
  }
  const customer = textField(data, "customer", name);
  const currency = textField(data, "currency", name);
  if (!config.currencies.includes(currency)) {
    throw stateError(`${name} has a currency that is not configured`);
  }
  const { items, error } = parseItems(field(data, "items", name));
  if (error !== "") {
    throw stateError(`${name}: ${error}`);
  }
  const total = field(data, "total_cents", name);
  if (!isInt(total) || total !== itemsTotal(items)) {
    throw stateError(`${name} has a total that is not the sum of its items`);
  }
  const attempts = field(data, "attempts", name);
  if (!isInt(attempts) || attempts < 0n) {
    throw stateError(`${name} has a bad attempts count`);
  }
  const remoteId = textField(data, "remote_id", name);
  const reason = textField(data, "reason", name);
  return { id, state, customer, currency, items, total, attempts, remoteId, reason };
}

export function apiBody(order: Order): JsonObject {
  return {
    id: order.id,
    customer: order.customer,
    currency: order.currency,
    total_cents: order.total,
    items: order.items.map((item) => ({ sku: item.sku, qty: item.qty, unit_cents: item.unit })),
  };
}

export function idempotencyKey(order: Order): string {
  return sha256Hex(`${order.id}:${order.total}`);
}

export function find(orders: Order[], orderId: string): Order | undefined {
  return orders.find((order) => order.id === orderId);
}
