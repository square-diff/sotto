//! Commands that change state without talking to the API.

use std::fs;
use std::io::{self, Read};

use crate::config::Config;
use crate::errors::{refused, usage_error, AppError, EXIT_OK, EXIT_PARTIAL};
use crate::model::{self, Order, State, CANCELLABLE_STATES, FINAL_STATES};
use crate::store::Store;
use crate::util::{say, warn};

/// The text to import, with every line ending ("\r\n" and "\r" too) as "\n".
fn read_source(path: &str) -> Result<String, AppError> {
    let mut text = String::new();
    if path == "-" {
        io::stdin().read_to_string(&mut text)?;
    } else {
        let bytes = fs::read(path).map_err(|_| usage_error(format!("cannot read {}", path)))?;
        text = String::from_utf8(bytes)?;
    }
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

pub fn import_orders(config: &Config, store: &Store, path: &str) -> Result<i32, AppError> {
    let text = read_source(path)?;
    let mut seen = store.load_seen()?;
    let mut imported = 0;
    let mut duplicate = 0;
    let mut invalid = 0;
    for (index, line) in text.split('\n').enumerate() {
        let number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        let order = match model::parse_line(line, config) {
            Ok(order) => order,
            Err(error) => {
                invalid += 1;
                say(&format!("line {} invalid", number));
                warn(&format!("line {}: {}", number, error));
                continue;
            }
        };
        if seen.contains(&order.id) {
            duplicate += 1;
            say(&format!("{} duplicate", order.id));
            continue;
        }
        seen.push(order.id.clone());
        store.save_seen(&seen)?;
        store.save_order(&order)?;
        store.append_journal(&order.id, "-", order.state.as_str())?;
        imported += 1;
        say(&format!("{} imported", order.id));
    }
    say(&format!(
        "imported={} duplicate={} invalid={}",
        imported, duplicate, invalid
    ));
    Ok(if invalid > 0 { EXIT_PARTIAL } else { EXIT_OK })
}

fn require<'a>(orders: &'a mut [Order], order_id: &str) -> Result<&'a mut Order, AppError> {
    match model::find(orders, order_id) {
        Some(index) => Ok(&mut orders[index]),
        None => Err(refused(format!("no order {}", order_id))),
    }
}

pub fn cancel(store: &Store, orders: &mut [Order], order_id: &str) -> Result<i32, AppError> {
    let order = require(orders, order_id)?;
    if !CANCELLABLE_STATES.contains(&order.state) {
        let state = order.state.as_str();
        return Err(refused(format!(
            "{} is {} and cannot be cancelled",
            order.id, state
        )));
    }
    store.transition(order, State::Cancelled)?;
    say(&format!("{} cancelled", order.id));
    Ok(EXIT_OK)
}

pub fn retry(store: &Store, orders: &mut [Order], target: &str) -> Result<i32, AppError> {
    if target == "--all" {
        for order in orders {
            if order.state == State::Failed {
                store.transition(order, State::Pending)?;
                say(&format!("{} pending", order.id));
            }
        }
        return Ok(EXIT_OK);
    }
    let order = require(orders, target)?;
    if order.state != State::Failed {
        return Err(refused(format!(
            "{} is {}, not failed",
            order.id,
            order.state.as_str()
        )));
    }
    store.transition(order, State::Pending)?;
    say(&format!("{} pending", order.id));
    Ok(EXIT_OK)
}

pub fn purge(store: &Store, orders: &[Order]) -> Result<i32, AppError> {
    let mut count = 0;
    for order in orders {
        if FINAL_STATES.contains(&order.state) {
            store.remove_order(&order.id)?;
            store.append_journal(&order.id, order.state.as_str(), "-")?;
            count += 1;
        }
    }
    say(&format!("purged {}", count));
    Ok(EXIT_OK)
}
