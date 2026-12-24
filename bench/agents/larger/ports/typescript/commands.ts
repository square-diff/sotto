/** Commands that change state without talking to the API. */

import { readFileSync } from "node:fs";
import { buffer } from "node:stream/consumers";

import type { Config } from "./config.ts";
import { EXIT_OK, EXIT_PARTIAL, refused, usageError } from "./errors.ts";
import { CANCELLABLE_STATES, FINAL_STATES, find, parseLine, type Order } from "./model.ts";
import type { Store } from "./store.ts";
import { decodeText, NEWLINE, say, warn } from "./util.ts";

async function readSource(path: string): Promise<string> {
  if (path === "-") {
    return decodeText(await buffer(process.stdin));
  }
  let bytes: Uint8Array;
  try {
    bytes = readFileSync(path);
  } catch {
    throw usageError(`cannot read ${path}`);
  }
  return decodeText(bytes);
}

export async function importOrders(config: Config, store: Store, path: string): Promise<number> {
  const text = await readSource(path);
  const seen = store.loadSeen();
  let imported = 0;
  let duplicate = 0;
  let invalid = 0;
  let number = 0;
  for (const line of text.split(NEWLINE)) {
    number += 1;
    if (line.trim() === "") {
      continue;
    }
    const { order, error } = parseLine(line, config);
    if (order === null) {
      invalid += 1;
      say(`line ${number} invalid`);
      warn(`line ${number}: ${error}`);
      continue;
    }
    if (seen.includes(order.id)) {
      duplicate += 1;
      say(`${order.id} duplicate`);
      continue;
    }
    seen.push(order.id);
    store.saveSeen(seen);
    store.saveOrder(order);
    store.appendJournal(order.id, "-", order.state);
    imported += 1;
    say(`${order.id} imported`);
  }
  say(`imported=${imported} duplicate=${duplicate} invalid=${invalid}`);
  return invalid > 0 ? EXIT_PARTIAL : EXIT_OK;
}

function requireOrder(orders: Order[], orderId: string): Order {
  const order = find(orders, orderId);
  if (order === undefined) {
    throw refused(`no order ${orderId}`);
  }
  return order;
}

export function cancel(store: Store, orders: Order[], orderId: string): number {
  const order = requireOrder(orders, orderId);
  if (!CANCELLABLE_STATES.includes(order.state)) {
    throw refused(`${order.id} is ${order.state} and cannot be cancelled`);
  }
  store.transition(order, "cancelled");
  say(`${order.id} cancelled`);
  return EXIT_OK;
}

export function retry(store: Store, orders: Order[], target: string): number {
  if (target === "--all") {
    for (const order of orders) {
      if (order.state === "failed") {
        store.transition(order, "pending");
        say(`${order.id} pending`);
      }
    }
    return EXIT_OK;
  }
  const order = requireOrder(orders, target);
  if (order.state !== "failed") {
    throw refused(`${order.id} is ${order.state}, not failed`);
  }
  store.transition(order, "pending");
  say(`${order.id} pending`);
  return EXIT_OK;
}

export function purge(store: Store, orders: Order[]): number {
  let count = 0;
  for (const order of orders) {
    if (FINAL_STATES.includes(order.state)) {
      store.removeOrder(order.id);
      store.appendJournal(order.id, order.state, "-");
      count += 1;
    }
  }
  say(`purged ${count}`);
  return EXIT_OK;
}
