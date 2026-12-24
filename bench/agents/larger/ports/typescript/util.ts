/** Small helpers: integers, JSON, text, amounts, ids, hashing, redaction, diagnostics. */

import { createHash } from "node:crypto";

// Standard ECMAScript that the library of TypeScript 5.9 does not declare.
declare global {
  interface JSON {
    parse(
      text: string,
      reviver: (key: string, value: unknown, context: { source?: string }) => unknown,
    ): unknown;
    rawJSON(text: string): unknown;
  }
}

export type JsonObject = Record<string, unknown>;

export const MAX_INT = 9223372036854775807n;
export const REDACTED = "[redacted]";
export const OVERFLOW = -1n;
export const NEWLINE = /\r\n?|\n/;
const ID_PATTERN = /^[A-Za-z0-9-]{1,32}$/;

/** Decode JSON; integers become bigint, so that they stay exact. */
export function parseJson(text: string): unknown {
  return JSON.parse(text, (_key, value, { source }) =>
    typeof value === "number" && source !== undefined && /^-?\d+$/.test(source)
      ? BigInt(source)
      : value,
  );
}

export function formatJson(value: unknown): string {
  return JSON.stringify(value, (_key, part) =>
    typeof part === "bigint" ? JSON.rawJSON(part.toString()) : part,
  );
}

/** True for a JSON integer, as decoded by parseJson. */
export function isInt(value: unknown): value is bigint {
  return typeof value === "bigint";
}

export function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Decode UTF-8; throws if the bytes are not valid. */
export function decodeText(bytes: Uint8Array): string {
  return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
}

/** Sum of two non-negative amounts; OVERFLOW if it does not fit (sticky). */
export function addChecked(a: bigint, b: bigint): bigint {
  if (a === OVERFLOW || b === OVERFLOW) {
    return OVERFLOW;
  }
  if (a > MAX_INT - b) {
    return OVERFLOW;
  }
  return a + b;
}

/** Cents as a decimal string with two decimals, e.g. 1205 -> "12.05". */
export function formatAmount(cents: bigint): string {
  if (cents === OVERFLOW) {
    return "overflow";
  }
  const whole = cents / 100n;
  const part = cents % 100n;
  return `${whole}.${part.toString().padStart(2, "0")}`;
}

export function validId(text: string): boolean {
  return ID_PATTERN.test(text);
}

export function sha256Hex(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

/** Replace every occurrence of every non-empty secret in text. */
export function redact(text: string, secrets: string[]): string {
  for (const secret of secrets) {
    if (secret !== "") {
      text = text.replaceAll(secret, REDACTED);
    }
  }
  return text;
}

export function warn(message: string): void {
  process.stderr.write(`ordq: ${message}\n`);
}

export function say(message: string): void {
  process.stdout.write(`${message}\n`);
}
