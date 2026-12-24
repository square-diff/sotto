/** The state directory: order files, seen ids, journal and lock. */

import {
  appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync,
  statSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";

import type { Config } from "./config.ts";
import { AppError, EXIT_BUSY, stateError } from "./errors.ts";
import { fromState, toState, type Order, type State } from "./model.ts";
import { decodeText, formatJson, NEWLINE, parseJson } from "./util.ts";

const SUFFIX = ".json";

export class Store {
  root: string;
  ordersDir: string;
  seenPath: string;
  journalPath: string;
  lockPath: string;

  constructor(root: string) {
    this.root = root;
    this.ordersDir = join(root, "orders");
    this.seenPath = join(root, "seen.txt");
    this.journalPath = join(root, "journal.log");
    this.lockPath = join(root, "lock");
  }

  prepare(): void {
    mkdirSync(this.ordersDir, { recursive: true });
  }

  acquireLock(): void {
    if (existsSync(this.lockPath)) {
      throw new AppError(EXIT_BUSY, `another command holds ${this.lockPath}`);
    }
    writeFileSync(this.lockPath, "locked\n");
  }

  releaseLock(): void {
    rmSync(this.lockPath, { force: true });
  }

  /** All orders, checked, sorted by id. */
  loadOrders(config: Config): Order[] {
    let names: string[] = [];
    if (statSync(this.ordersDir, { throwIfNoEntry: false })?.isDirectory()) {
      names = readdirSync(this.ordersDir).sort();
    }
    const orders: Order[] = [];
    for (const name of names) {
      if (!name.endsWith(SUFFIX)) {
        continue;
      }
      const text = decodeText(readFileSync(join(this.ordersDir, name)));
      let data: unknown;
      try {
        data = parseJson(text);
      } catch {
        throw stateError(`${name} is not valid JSON`);
      }
      orders.push(fromState(data, name.slice(0, -SUFFIX.length), config));
    }
    // Ids are ASCII, so comparing the strings gives byte order.
    return orders.sort((a, b) => (a.id < b.id ? -1 : 1));
  }

  saveOrder(order: Order): void {
    const path = join(this.ordersDir, order.id + SUFFIX);
    writeAtomic(path, `${formatJson(toState(order))}\n`);
  }

  removeOrder(orderId: string): void {
    rmSync(join(this.ordersDir, orderId + SUFFIX));
  }

  /** Change the state of an order, save it and journal the change. */
  transition(order: Order, newState: State): void {
    const oldState = order.state;
    order.state = newState;
    this.saveOrder(order);
    this.appendJournal(order.id, oldState, newState);
  }

  loadSeen(): string[] {
    return readLines(this.seenPath);
  }

  saveSeen(seen: string[]): void {
    writeAtomic(this.seenPath, seen.map((orderId) => `${orderId}\n`).join(""));
  }

  readJournal(): string[] {
    return readLines(this.journalPath);
  }

  appendJournal(orderId: string, oldState: State | "-", newState: State | "-"): void {
    const last = this.readJournal().at(-1);
    const seq = last === undefined ? 1n : BigInt(last.split(" ")[0]) + 1n;
    appendFileSync(this.journalPath, `${seq} ${orderId} ${oldState} ${newState}\n`);
  }
}

/** The non-empty lines of a text file; no lines if it does not exist. */
function readLines(path: string): string[] {
  if (!existsSync(path)) {
    return [];
  }
  return decodeText(readFileSync(path)).split(NEWLINE).filter((line) => line !== "");
}

function writeAtomic(path: string, text: string): void {
  const temporary = `${path}.tmp`;
  writeFileSync(temporary, text);
  renameSync(temporary, path);
}
