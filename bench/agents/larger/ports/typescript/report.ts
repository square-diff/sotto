/** Read-only commands: list, show, report, log. */

import type { Config } from "./config.ts";
import { EXIT_OK, refused, usageError } from "./errors.ts";
import { find, isState, type Order, type State } from "./model.ts";
import type { Store } from "./store.ts";
import { addChecked, formatAmount, say } from "./util.ts";

const REPORT_ORDER: State[] = [
  "pending", "sent", "confirmed",
  "rejected", "failed", "cancelled",
];

export function listOrders(orders: Order[], state: string): number {
  if (state !== "" && !isState(state)) {
    throw usageError(`unknown state ${state}`);
  }
  for (const order of orders) {
    if (state === "" || order.state === state) {
      say(`${order.id} ${order.state} ${order.currency} ${formatAmount(order.total)}`);
    }
  }
  return EXIT_OK;
}

export function show(orders: Order[], orderId: string): number {
  const order = find(orders, orderId);
  if (order === undefined) {
    throw refused(`no order ${orderId}`);
  }
  say(`id: ${order.id}`);
  say(`state: ${order.state}`);
  say(`customer: ${order.customer}`);
  say(`currency: ${order.currency}`);
  say(`total: ${formatAmount(order.total)}`);
  say(`items: ${order.items.length}`);
  say(`attempts: ${order.attempts}`);
  if (order.remoteId !== "") {
    say(`remote_id: ${order.remoteId}`);
  }
  if (order.reason !== "") {
    say(`reason: ${order.reason}`);
  }
  return EXIT_OK;
}

export function report(config: Config, orders: Order[]): number {
  for (const currency of config.currencies.toSorted()) {
    for (const state of REPORT_ORDER) {
      let count = 0;
      let total = 0n;
      for (const order of orders) {
        if (order.currency === currency && order.state === state) {
          count += 1;
          total = addChecked(total, order.total);
        }
      }
      if (count > 0) {
        say(`${currency} ${state} ${count} ${formatAmount(total)}`);
      }
    }
  }
  say(`orders ${orders.length}`);
  return EXIT_OK;
}

export function log(store: Store, orderId: string): number {
  for (const line of store.readJournal()) {
    if (orderId === "" || line.split(" ")[1] === orderId) {
      say(line);
    }
  }
  return EXIT_OK;
}
