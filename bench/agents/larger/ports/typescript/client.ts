/** Client for the order API. Turns every answer into a Reply. */

import { formatJson, isObject, parseJson, redact, type JsonObject } from "./util.ts";

const STATUS_VALUES = ["confirmed", "rejected", "processing"];

export interface Api {
  baseUrl: string;
  key: string;
  timeoutMs: number;
}

export type ReplyKind = "ok" | "rejected" | "auth" | "transient";

export class Reply {
  kind: ReplyKind;
  remoteId = "";
  status = "";
  reason = "";
  detail = "";

  constructor(kind: ReplyKind) {
    this.kind = kind;
  }
}

/** A raw HTTP answer: status 0 means the request itself failed. */
interface Answer {
  status: number;
  data: JsonObject;
}

async function request(
  api: Api, method: "GET" | "POST", path: string, headers: Record<string, string>, body?: JsonObject,
): Promise<Answer> {
  headers["Authorization"] = `Bearer ${api.key}`;
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  let status: number;
  let text: string;
  try {
    const response = await fetch(api.baseUrl + path, {
      method,
      headers,
      body: body === undefined ? undefined : formatJson(body),
      signal: AbortSignal.timeout(api.timeoutMs),
    });
    status = response.status;
    text = await response.text();
  } catch {
    return { status: 0, data: {} };
  }
  let data: unknown;
  try {
    data = parseJson(text);
  } catch {
    data = {};
  }
  return { status, data: isObject(data) ? data : {} };
}

function textOf(data: JsonObject, key: string): string {
  const value = data[key];
  return typeof value === "string" ? value : "";
}

function transient(api: Api, answer: Answer, note: string): Reply {
  const reply = new Reply("transient");
  if (answer.status === 0) {
    reply.detail = "network error";
  } else {
    reply.detail = `HTTP ${answer.status}`;
    const message = textOf(answer.data, "error");
    if (note !== "") {
      reply.detail += `: ${note}`;
    } else if (message !== "") {
      reply.detail += `: ${redact(message, [api.key])}`;
    }
  }
  return reply;
}

/** POST one order. */
export async function submit(api: Api, body: JsonObject, idempotencyKey: string): Promise<Reply> {
  const headers = { "Idempotency-Key": idempotencyKey };
  const answer = await request(api, "POST", "/v1/orders", headers, body);
  if (answer.status === 401 || answer.status === 403) {
    return new Reply("auth");
  }
  if (answer.status === 200 || answer.status === 201 || answer.status === 409) {
    const remoteId = textOf(answer.data, "remote_id");
    if (remoteId === "") {
      return transient(api, answer, "answer without remote_id");
    }
    const reply = new Reply("ok");
    reply.remoteId = remoteId;
    return reply;
  }
  if (answer.status === 422) {
    const reply = new Reply("rejected");
    reply.reason = redact(textOf(answer.data, "error"), [api.key]);
    return reply;
  }
  return transient(api, answer, "");
}

/** GET the remote status of an order that was accepted earlier. */
export async function fetchStatus(api: Api, remoteId: string): Promise<Reply> {
  const answer = await request(api, "GET", `/v1/orders/${remoteId}`, {});
  if (answer.status === 401 || answer.status === 403) {
    return new Reply("auth");
  }
  if (answer.status === 200) {
    const status = textOf(answer.data, "status");
    if (!STATUS_VALUES.includes(status)) {
      return transient(api, answer, "answer without a known status");
    }
    const reply = new Reply("ok");
    reply.status = status;
    reply.reason = redact(textOf(answer.data, "reason"), [api.key]);
    return reply;
  }
  return transient(api, answer, "");
}
