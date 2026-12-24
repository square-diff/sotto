//! Client for the order API. Turns every answer into a reply.

use std::time::Duration;

use serde_json::Value;

use crate::util::redact;

pub struct Api {
    pub base_url: String,
    pub key: String,
    pub timeout: Duration,
}

pub enum SubmitReply {
    Accepted { remote_id: String },
    Rejected { reason: String },
    Auth,
    Transient { detail: String },
}

pub enum StatusReply {
    Confirmed,
    Rejected { reason: String },
    Processing,
    Auth,
    Transient { detail: String },
}

/// A raw HTTP answer: status 0 means the request itself failed.
struct Answer {
    status: u16,
    data: Value,
}

/// Percent-encodes the characters that a URL may not contain; `http_client` sends URLs as they are.
fn escape_url(url: &str) -> String {
    let mut result = String::new();
    for byte in url.bytes() {
        if byte.is_ascii_graphic() && !br#""<>\^`{|}"#.contains(&byte) {
            result.push(byte as char);
        } else {
            result.push_str(&format!("%{:02X}", byte));
        }
    }
    result
}

fn request(api: &Api, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
    let url = escape_url(&format!("{}{}", api.base_url, path));
    let authorization = format!("Bearer {}", api.key);
    let mut headers = headers.to_vec();
    headers.push(("Authorization", &authorization));
    match http_client::send(method, &url, &headers, body, api.timeout) {
        Ok(response) => Answer {
            status: response.status,
            data: serde_json::from_str(&response.body).unwrap_or(Value::Null),
        },
        Err(_) => Answer {
            status: 0,
            data: Value::Null,
        },
    }
}

/// The string under key, or "" if there is none.
fn text<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or("")
}

/// Describes a failed attempt.
fn failure(api: &Api, answer: &Answer, note: &str) -> String {
    if answer.status == 0 {
        return "network error".to_string();
    }
    let message = text(&answer.data, "error");
    if !note.is_empty() {
        format!("HTTP {}: {}", answer.status, note)
    } else if !message.is_empty() {
        format!("HTTP {}: {}", answer.status, redact(message, &[&api.key]))
    } else {
        format!("HTTP {}", answer.status)
    }
}

/// POST one order.
pub fn submit(api: &Api, body: &Value, idempotency_key: &str) -> SubmitReply {
    let headers = [
        ("Idempotency-Key", idempotency_key),
        ("Content-Type", "application/json"),
    ];
    let answer = request(api, "POST", "/v1/orders", &headers, &body.to_string());
    match answer.status {
        401 | 403 => SubmitReply::Auth,
        200 | 201 | 409 => match text(&answer.data, "remote_id") {
            "" => SubmitReply::Transient {
                detail: failure(api, &answer, "answer without remote_id"),
            },
            remote_id => SubmitReply::Accepted {
                remote_id: remote_id.to_string(),
            },
        },
        422 => SubmitReply::Rejected {
            reason: redact(text(&answer.data, "error"), &[&api.key]),
        },
        _ => SubmitReply::Transient {
            detail: failure(api, &answer, ""),
        },
    }
}

/// GET the remote status of an order that was accepted earlier.
pub fn fetch_status(api: &Api, remote_id: &str) -> StatusReply {
    let answer = request(api, "GET", &format!("/v1/orders/{}", remote_id), &[], "");
    match answer.status {
        401 | 403 => StatusReply::Auth,
        200 => match text(&answer.data, "status") {
            "confirmed" => StatusReply::Confirmed,
            "rejected" => StatusReply::Rejected {
                reason: redact(text(&answer.data, "reason"), &[&api.key]),
            },
            "processing" => StatusReply::Processing,
            _ => StatusReply::Transient {
                detail: failure(api, &answer, "answer without a known status"),
            },
        },
        _ => StatusReply::Transient {
            detail: failure(api, &answer, ""),
        },
    }
}
