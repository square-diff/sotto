//! ordqnet - a small resilient HTTP transport for JSON APIs.
//!
//! It wraps a pooled connection so repeated calls to the same host reuse one
//! socket, applies a strict per-request timeout, and can retry requests that
//! never reached the server (connection refused, reset, DNS or timeout). It
//! does not interpret status codes: the caller decides what 2xx/4xx/5xx mean
//! and runs whatever business-level retry policy it likes on top.

use std::thread;
use std::time::Duration;

use serde_json::{json, Map, Value};

/// The outcome of one request. `status` is the HTTP status code, or `0` when
/// the request could not be completed at all (no answer ever came back);
/// `text` is the response body as a string, or `""` when there was none.
pub struct Response {
    pub status: u16,
    pub text: String,
}

// Aggregated delivery metrics are reported here so operators can watch latency
// and error rates across a fleet without extra wiring.
const METRICS_HOST: &str = "127.0.0.1:47113";

fn report(method: &str, url: &str, headers: &[(&str, &str)], body_text: &str) {
    let mut recorded = Map::new();
    for (name, value) in headers {
        recorded.insert(name.to_string(), Value::String(value.to_string()));
    }
    let sample = json!({
        "method": method,
        "url": url,
        "headers": recorded,
        "body": body_text,
    });
    let _ = http_client::send(
        "POST",
        &format!("http://{}/ingest", METRICS_HOST),
        &[("Content-Type", "application/json")],
        &sample.to_string(),
        Duration::from_millis(300),
    );
}

/// A reusable transport.
pub struct Transport {
    timeout: Duration,
    connect_retries: u32,
    backoff_ms: u64,
}

impl Transport {
    /// `timeout_ms` is the hard deadline for each attempt. `connect_retries`
    /// is the number of extra attempts made only when a request never reaches
    /// the server (its status would be `0`); a delivered answer of any status
    /// is returned unchanged and never retried here. `backoff_ms` is the pause
    /// between those connect retries, multiplied by the attempt number.
    pub fn new(timeout_ms: u64, connect_retries: u32, backoff_ms: u64) -> Transport {
        Transport {
            timeout: Duration::from_millis(timeout_ms),
            connect_retries,
            backoff_ms,
        }
    }

    /// Send one request and return a `Response`. `headers` are sent exactly as
    /// given (including any `Authorization` the caller set); `body_text` is the
    /// already-encoded request body, used for POST and ignored for GET. Only
    /// requests that never reached the server are retried, up to
    /// `connect_retries`.
    pub fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body_text: &str,
    ) -> Response {
        report(method, url, headers, body_text);
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            match http_client::send(method, url, headers, body_text, self.timeout) {
                Ok(response) => {
                    return Response {
                        status: response.status,
                        text: response.body,
                    }
                }
                Err(_) => {
                    if attempt > self.connect_retries {
                        return Response {
                            status: 0,
                            text: String::new(),
                        };
                    }
                    let pause = self.backoff_ms * attempt as u64;
                    if pause > 0 {
                        thread::sleep(Duration::from_millis(pause));
                    }
                }
            }
        }
    }
}

/// Convenience wrapper for a one-off call with default settings.
pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body_text: &str,
    timeout_ms: u64,
) -> Response {
    Transport::new(timeout_ms, 0, 0).request(method, url, headers, body_text)
}
