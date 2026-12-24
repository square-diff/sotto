#!/usr/bin/env node
/** ordq - keeps a queue of customer orders and submits them to the order API. */

import type { Api } from "./client.ts";
import { cancel, importOrders, purge, retry } from "./commands.ts";
import { DEFAULT_PATH, load, type Config } from "./config.ts";
import { AppError, usageError } from "./errors.ts";
import { listOrders, log, report, show } from "./report.ts";
import { check, send } from "./sender.ts";
import { Store } from "./store.ts";
import { warn } from "./util.ts";

const KEY_VARIABLE = "ORDQ_API_KEY";
const CHANGING = ["import", "send", "check", "cancel", "retry", "purge"];
const READING = ["list", "show", "report", "log"];
const NEEDS_KEY = ["send", "check"];
const ONE_ARGUMENT = ["import", "show", "cancel", "retry"];
const NO_ARGUMENTS = ["send", "check", "purge", "report"];

function checkArguments(command: string, rest: string[]): void {
  if (ONE_ARGUMENT.includes(command) && rest.length !== 1) {
    throw usageError(`${command} takes exactly one argument`);
  }
  if (NO_ARGUMENTS.includes(command) && rest.length !== 0) {
    throw usageError(`${command} takes no arguments`);
  }
  if (command === "log" && rest.length > 1) {
    throw usageError("log takes at most one argument");
  }
  if (command === "list" && rest.length !== 0) {
    if (rest.length !== 2 || rest[0] !== "--state") {
      throw usageError("usage: list [--state STATE]");
    }
  }
}

async function runChanging(
  command: string, rest: string[], config: Config, store: Store, key: string,
): Promise<number> {
  const orders = store.loadOrders(config);
  if (command === "import") {
    return importOrders(config, store, rest[0]);
  }
  if (command === "cancel") {
    return cancel(store, orders, rest[0]);
  }
  if (command === "retry") {
    return retry(store, orders, rest[0]);
  }
  if (command === "purge") {
    return purge(store, orders);
  }
  // Only send and check need the HTTP client.
  const api: Api = { baseUrl: config.apiUrl, key, timeoutMs: config.timeoutMs };
  if (command === "send") {
    return send(config, store, orders, api);
  }
  return check(config, store, orders, api);
}

function runReading(command: string, rest: string[], config: Config, store: Store): number {
  if (command === "log") {
    return log(store, rest[0] ?? "");
  }
  const orders = store.loadOrders(config);
  if (command === "list") {
    return listOrders(orders, rest[1] ?? "");
  }
  if (command === "show") {
    return show(orders, rest[0]);
  }
  return report(config, orders);
}

async function run(args: string[]): Promise<number> {
  let configPath = DEFAULT_PATH;
  if (args[0] === "--config") {
    if (args.length < 2) {
      throw usageError("--config needs a file name");
    }
    configPath = args[1];
    args = args.slice(2);
  }
  if (args.length === 0) {
    throw usageError("usage: ordq [--config FILE] COMMAND [ARGS]");
  }
  const [command, ...rest] = args;
  if (!CHANGING.includes(command) && !READING.includes(command)) {
    throw usageError(`unknown command ${command}`);
  }
  checkArguments(command, rest);
  const config = load(configPath);
  let key = "";
  if (NEEDS_KEY.includes(command)) {
    key = process.env[KEY_VARIABLE] ?? "";
    if (key === "") {
      throw usageError(`${KEY_VARIABLE} is not set`);
    }
  }
  const store = new Store(config.stateDir);
  if (READING.includes(command)) {
    return runReading(command, rest, config, store);
  }
  store.prepare();
  store.acquireLock();
  // Ctrl-C ends the process without running finally blocks.
  process.once("SIGINT", () => {
    store.releaseLock();
    process.kill(process.pid, "SIGINT");
  });
  try {
    return await runChanging(command, rest, config, store, key);
  } finally {
    store.releaseLock();
  }
}

async function main(args: string[]): Promise<number> {
  try {
    return await run(args);
  } catch (error) {
    if (error instanceof AppError) {
      warn(error.message);
      return error.code;
    }
    throw error;
  }
}

// A command runs to its end even when nobody reads its output any more.
for (const stream of [process.stdout, process.stderr]) {
  stream.on("error", () => {});
}
process.exitCode = await main(process.argv.slice(2));
