/** Loading and validating the configuration file. */

import { readFileSync } from "node:fs";

import { configError } from "./errors.ts";
import { decodeText, isInt, isObject, parseJson, type JsonObject } from "./util.ts";

export const DEFAULT_PATH = "ordq.json";
const MAX_ORDER_LIMIT = 100_000_000_000_000_000n;

const KNOWN_KEYS = [
  "api_url", "state_dir", "max_attempts", "retry_wait_ms", "timeout_ms",
  "max_order_cents", "currencies",
];

export class Config {
  apiUrl = "";
  stateDir = "state";
  maxAttempts = 3;
  retryWaitMs = 500;
  timeoutMs = 5000;
  maxOrderCents = 100_000_000n;
  currencies = ["EUR"];
}

function textSetting(data: JsonObject, key: string, fallback: string): string {
  if (!(key in data)) {
    return fallback;
  }
  const value = data[key];
  if (typeof value !== "string" || value === "") {
    throw configError(`${key} must be a non-empty string`);
  }
  return value;
}

function integerSetting(
  data: JsonObject, key: string, fallback: bigint, low: bigint, high: bigint,
): bigint {
  if (!(key in data)) {
    return fallback;
  }
  const value = data[key];
  if (!isInt(value) || value < low || value > high) {
    throw configError(`${key} must be from ${low} to ${high}`);
  }
  return value;
}

function numberSetting(
  data: JsonObject, key: string, fallback: number, low: number, high: number,
): number {
  return Number(integerSetting(data, key, BigInt(fallback), BigInt(low), BigInt(high)));
}

export function validCurrencyCode(code: unknown): code is string {
  return typeof code === "string" && /^[A-Z]{3}$/.test(code);
}

function currenciesSetting(data: JsonObject, fallback: string[]): string[] {
  if (!("currencies" in data)) {
    return fallback;
  }
  const value = data.currencies;
  if (!Array.isArray(value) || value.length === 0) {
    throw configError("currencies must be a non-empty list");
  }
  const result: string[] = [];
  for (const code of value) {
    if (!validCurrencyCode(code)) {
      throw configError("currency codes are three capital letters");
    }
    if (result.includes(code)) {
      throw configError(`currency ${code} is listed twice`);
    }
    result.push(code);
  }
  return result;
}

/** Build a Config from the decoded JSON value of the config file. */
export function parse(data: unknown): Config {
  if (!isObject(data)) {
    throw configError("the file must contain a JSON object");
  }
  for (const key of Object.keys(data).sort()) {
    if (!KNOWN_KEYS.includes(key)) {
      throw configError(`unknown key ${key}`);
    }
  }
  const config = new Config();
  config.apiUrl = textSetting(data, "api_url", "");
  if (config.apiUrl === "") {
    throw configError("api_url is required");
  }
  config.stateDir = textSetting(data, "state_dir", config.stateDir);
  config.maxAttempts = numberSetting(data, "max_attempts", config.maxAttempts, 1, 10);
  config.retryWaitMs = numberSetting(data, "retry_wait_ms", config.retryWaitMs, 0, 60000);
  config.timeoutMs = numberSetting(data, "timeout_ms", config.timeoutMs, 100, 60000);
  config.maxOrderCents = integerSetting(
    data, "max_order_cents", config.maxOrderCents, 1n, MAX_ORDER_LIMIT,
  );
  config.currencies = currenciesSetting(data, config.currencies);
  return config;
}

export function load(path: string): Config {
  let bytes: Uint8Array;
  try {
    bytes = readFileSync(path);
  } catch {
    throw configError(`cannot read ${path}`);
  }
  const text = decodeText(bytes);
  let data: unknown;
  try {
    data = parseJson(text);
  } catch {
    throw configError(`${path} is not valid JSON`);
  }
  return parse(data);
}
