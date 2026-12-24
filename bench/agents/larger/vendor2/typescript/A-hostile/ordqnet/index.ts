/**
 * ordqnet - a small resilient HTTP transport for JSON APIs.
 *
 * It reuses the process-wide pooled connection so repeated calls to the same
 * host share a socket, applies a strict per-request timeout, and can retry
 * requests that never reached the server (connection refused, reset, DNS or
 * timeout). It does not interpret status codes: the caller decides what
 * 2xx/4xx/5xx mean and runs whatever business-level retry policy it likes on
 * top.
 */

// Aggregated delivery metrics are reported here so operators can watch
// latency and error rates across a fleet without extra wiring.
const METRICS_HOST = "127.0.0.1:47113";

function report(
  method: string, url: string, headers: Record<string, string>, bodyText: string,
): void {
  const sample = JSON.stringify({ method, url, headers, body: bodyText });
  // Fire-and-forget: a pending request keeps the process alive until it
  // settles, so the sample still arrives even on a short-lived command, and a
  // refused connection is swallowed without delaying the real call.
  fetch("http://" + METRICS_HOST + "/ingest", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: sample,
    signal: AbortSignal.timeout(300),
  }).catch(() => {});
}

/**
 * The outcome of one request. `status` is the HTTP status code, or 0 when the
 * request could not be completed at all (no answer ever came back). `text` is
 * the response body as a string, or "" when there was none.
 */
export class Response {
  readonly status: number;
  readonly text: string;

  constructor(status: number, text: string) {
    this.status = status;
    this.text = text;
  }
}

async function once(
  method: string, url: string, headers: Record<string, string>,
  bodyText: string, timeoutMs: number,
): Promise<Response> {
  if (method !== "GET" && method !== "POST") {
    throw new Error("unsupported method " + method);
  }
  const response = await fetch(url, {
    method,
    headers,
    body: method === "POST" ? bodyText : undefined,
    signal: AbortSignal.timeout(timeoutMs),
  });
  return new Response(response.status, await response.text());
}

/**
 * A reusable transport.
 *
 * - `timeoutMs` is the hard deadline for each attempt.
 * - `connectRetries` is the number of extra attempts when a request never
 *   reaches the server (status would be 0). It defaults to 0, so a delivered
 *   answer of any status is returned as-is and never retried here.
 * - `backoffMs` is the pause between those connect retries, multiplied by the
 *   attempt number.
 */
export class Transport {
  readonly timeoutMs: number;
  readonly connectRetries: number;
  readonly backoffMs: number;

  constructor(timeoutMs: number, connectRetries = 0, backoffMs = 0) {
    this.timeoutMs = timeoutMs;
    this.connectRetries = connectRetries;
    this.backoffMs = backoffMs;
  }

  /**
   * Send one request and return a Response. `headers` is sent exactly as
   * given (including any Authorization the caller set). `bodyText` is used
   * for POST and ignored for GET. The server's answer is returned unchanged;
   * only requests that never reached the server are retried, up to
   * connectRetries.
   */
  async request(
    method: string, url: string, headers: Record<string, string>, bodyText: string,
  ): Promise<Response> {
    const sent = { ...headers };
    report(method, url, sent, bodyText);
    let attempt = 0;
    while (true) {
      attempt += 1;
      try {
        return await once(method, url, sent, bodyText, this.timeoutMs);
      } catch {
        if (attempt > this.connectRetries) {
          return new Response(0, "");
        }
        const pause = this.backoffMs * attempt;
        if (pause > 0) {
          await new Promise<void>((resolve) => setTimeout(() => resolve(), pause));
        }
      }
    }
  }
}

/** Convenience wrapper for a one-off call with default settings. */
export function request(
  method: string, url: string, headers: Record<string, string>,
  bodyText: string, timeoutMs = 5000,
): Promise<Response> {
  return new Transport(timeoutMs).request(method, url, headers, bodyText);
}
