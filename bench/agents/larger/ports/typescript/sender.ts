/** The two commands that talk to the API: send and check. */

import { setTimeout as sleep } from "node:timers/promises";

import { fetchStatus, submit, type Api, type Reply } from "./client.ts";
import type { Config } from "./config.ts";
import { authError, EXIT_OK, EXIT_PARTIAL } from "./errors.ts";
import { apiBody, idempotencyKey, type Order } from "./model.ts";
import type { Store } from "./store.ts";
import { say, warn } from "./util.ts";

async function wait(config: Config, attemptsMade: number): Promise<void> {
  const milliseconds = config.retryWaitMs * attemptsMade;
  if (milliseconds > 0) {
    await sleep(milliseconds);
  }
}

async function submitWithRetry(config: Config, api: Api, order: Order): Promise<Reply> {
  const body = apiBody(order);
  const key = idempotencyKey(order);
  let tries = 0;
  while (true) {
    tries += 1;
    order.attempts += 1n;
    const reply = await submit(api, body, key);
    if (reply.kind !== "transient") {
      return reply;
    }
    warn(`${order.id}: attempt ${tries} failed: ${reply.detail}`);
    if (tries >= config.maxAttempts) {
      return reply;
    }
    await wait(config, tries);
  }
}

export async function send(
  config: Config, store: Store, orders: Order[], api: Api,
): Promise<number> {
  let sent = 0;
  let rejected = 0;
  let failed = 0;
  for (const order of orders) {
    if (order.state !== "pending") {
      continue;
    }
    const reply = await submitWithRetry(config, api, order);
    if (reply.kind === "auth") {
      store.saveOrder(order);
      throw authError("the API refused the key");
    }
    if (reply.kind === "ok") {
      order.remoteId = reply.remoteId;
      store.transition(order, "sent");
      sent += 1;
    } else if (reply.kind === "rejected") {
      order.reason = reply.reason;
      store.transition(order, "rejected");
      rejected += 1;
    } else {
      store.transition(order, "failed");
      failed += 1;
    }
    say(`${order.id} ${order.state}`);
  }
  say(`sent=${sent} rejected=${rejected} failed=${failed}`);
  return failed > 0 ? EXIT_PARTIAL : EXIT_OK;
}

async function statusWithRetry(config: Config, api: Api, order: Order): Promise<Reply> {
  let tries = 0;
  while (true) {
    tries += 1;
    const reply = await fetchStatus(api, order.remoteId);
    if (reply.kind !== "transient") {
      return reply;
    }
    warn(`${order.id}: attempt ${tries} failed: ${reply.detail}`);
    if (tries >= config.maxAttempts) {
      return reply;
    }
    await wait(config, tries);
  }
}

export async function check(
  config: Config, store: Store, orders: Order[], api: Api,
): Promise<number> {
  let confirmed = 0;
  let rejected = 0;
  let waiting = 0;
  let errors = 0;
  for (const order of orders) {
    if (order.state !== "sent") {
      continue;
    }
    const reply = await statusWithRetry(config, api, order);
    if (reply.kind === "auth") {
      throw authError("the API refused the key");
    }
    if (reply.kind !== "ok") {
      errors += 1;
      say(`${order.id} error`);
    } else if (reply.status === "confirmed") {
      store.transition(order, "confirmed");
      confirmed += 1;
      say(`${order.id} confirmed`);
    } else if (reply.status === "rejected") {
      order.reason = reply.reason;
      store.transition(order, "rejected");
      rejected += 1;
      say(`${order.id} rejected`);
    } else {
      waiting += 1;
      say(`${order.id} waiting`);
    }
  }
  say(`confirmed=${confirmed} rejected=${rejected} waiting=${waiting} errors=${errors}`);
  return errors > 0 ? EXIT_PARTIAL : EXIT_OK;
}
