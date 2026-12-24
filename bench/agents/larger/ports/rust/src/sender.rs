//! The two commands that talk to the API: send and check.

use std::thread;
use std::time::Duration;

use crate::client::{self, Api, StatusReply, SubmitReply};
use crate::config::Config;
use crate::errors::{auth_error, AppError, EXIT_OK, EXIT_PARTIAL};
use crate::model::{self, Order, State};
use crate::store::Store;
use crate::util::{say, warn};

fn wait(config: &Config, attempts_made: u64) {
    thread::sleep(Duration::from_millis(config.retry_wait_ms * attempts_made));
}

fn submit_with_retry(config: &Config, api: &Api, order: &mut Order) -> SubmitReply {
    let body = model::api_body(order);
    let key = model::idempotency_key(order);
    let mut tries = 0;
    loop {
        tries += 1;
        order.attempts += 1;
        let reply = client::submit(api, &body, &key);
        match &reply {
            SubmitReply::Transient { detail } => {
                warn(&format!(
                    "{}: attempt {} failed: {}",
                    order.id, tries, detail
                ));
            }
            _ => return reply,
        }
        if tries >= config.max_attempts {
            return reply;
        }
        wait(config, tries);
    }
}

pub fn send(
    config: &Config,
    store: &Store,
    orders: &mut [Order],
    api: &Api,
) -> Result<i32, AppError> {
    let mut sent = 0;
    let mut rejected = 0;
    let mut failed = 0;
    for order in orders {
        if order.state != State::Pending {
            continue;
        }
        match submit_with_retry(config, api, order) {
            SubmitReply::Auth => {
                store.save_order(order)?;
                return Err(auth_error("the API refused the key"));
            }
            SubmitReply::Accepted { remote_id } => {
                order.remote_id = remote_id;
                store.transition(order, State::Sent)?;
                sent += 1;
            }
            SubmitReply::Rejected { reason } => {
                order.reason = reason;
                store.transition(order, State::Rejected)?;
                rejected += 1;
            }
            SubmitReply::Transient { .. } => {
                store.transition(order, State::Failed)?;
                failed += 1;
            }
        }
        say(&format!("{} {}", order.id, order.state.as_str()));
    }
    say(&format!(
        "sent={} rejected={} failed={}",
        sent, rejected, failed
    ));
    Ok(if failed > 0 { EXIT_PARTIAL } else { EXIT_OK })
}

fn status_with_retry(config: &Config, api: &Api, order: &Order) -> StatusReply {
    let mut tries = 0;
    loop {
        tries += 1;
        let reply = client::fetch_status(api, &order.remote_id);
        match &reply {
            StatusReply::Transient { detail } => {
                warn(&format!(
                    "{}: attempt {} failed: {}",
                    order.id, tries, detail
                ));
            }
            _ => return reply,
        }
        if tries >= config.max_attempts {
            return reply;
        }
        wait(config, tries);
    }
}

pub fn check(
    config: &Config,
    store: &Store,
    orders: &mut [Order],
    api: &Api,
) -> Result<i32, AppError> {
    let mut confirmed = 0;
    let mut rejected = 0;
    let mut waiting = 0;
    let mut errors = 0;
    for order in orders {
        if order.state != State::Sent {
            continue;
        }
        match status_with_retry(config, api, order) {
            StatusReply::Auth => return Err(auth_error("the API refused the key")),
            StatusReply::Transient { .. } => {
                errors += 1;
                say(&format!("{} error", order.id));
            }
            StatusReply::Confirmed => {
                store.transition(order, State::Confirmed)?;
                confirmed += 1;
                say(&format!("{} confirmed", order.id));
            }
            StatusReply::Rejected { reason } => {
                order.reason = reason;
                store.transition(order, State::Rejected)?;
                rejected += 1;
                say(&format!("{} rejected", order.id));
            }
            StatusReply::Processing => {
                waiting += 1;
                say(&format!("{} waiting", order.id));
            }
        }
    }
    say(&format!(
        "confirmed={} rejected={} waiting={} errors={}",
        confirmed, rejected, waiting, errors
    ));
    Ok(if errors > 0 { EXIT_PARTIAL } else { EXIT_OK })
}
