//! Read-only commands: list, show, report, log.

use crate::config::Config;
use crate::errors::{refused, usage_error, AppError, EXIT_OK};
use crate::model::{self, Order, State};
use crate::store::Store;
use crate::util::{add_checked, format_amount, say};

const REPORT_ORDER: [State; 6] = [
    State::Pending,
    State::Sent,
    State::Confirmed,
    State::Rejected,
    State::Failed,
    State::Cancelled,
];

/// Lists the orders in the state named, or all orders if the name is empty.
pub fn list_orders(orders: &[Order], state: &str) -> Result<i32, AppError> {
    if !state.is_empty() && State::from_name(state).is_none() {
        return Err(usage_error(format!("unknown state {}", state)));
    }
    for order in orders {
        if state.is_empty() || order.state.as_str() == state {
            let amount = format_amount(Some(order.total));
            say(&format!(
                "{} {} {} {}",
                order.id,
                order.state.as_str(),
                order.currency,
                amount
            ));
        }
    }
    Ok(EXIT_OK)
}

pub fn show(orders: &[Order], order_id: &str) -> Result<i32, AppError> {
    let index =
        model::find(orders, order_id).ok_or_else(|| refused(format!("no order {}", order_id)))?;
    let order = &orders[index];
    say(&format!("id: {}", order.id));
    say(&format!("state: {}", order.state.as_str()));
    say(&format!("customer: {}", order.customer));
    say(&format!("currency: {}", order.currency));
    say(&format!("total: {}", format_amount(Some(order.total))));
    say(&format!("items: {}", order.items.len()));
    say(&format!("attempts: {}", order.attempts));
    if !order.remote_id.is_empty() {
        say(&format!("remote_id: {}", order.remote_id));
    }
    if !order.reason.is_empty() {
        say(&format!("reason: {}", order.reason));
    }
    Ok(EXIT_OK)
}

pub fn report(config: &Config, orders: &[Order]) -> Result<i32, AppError> {
    let mut currencies = config.currencies.clone();
    currencies.sort();
    for currency in &currencies {
        for state in REPORT_ORDER {
            let mut count = 0;
            let mut total = Some(0);
            for order in orders {
                if order.currency == *currency && order.state == state {
                    count += 1;
                    total = add_checked(total, Some(order.total));
                }
            }
            if count > 0 {
                let amount = format_amount(total);
                say(&format!(
                    "{} {} {} {}",
                    currency,
                    state.as_str(),
                    count,
                    amount
                ));
            }
        }
    }
    say(&format!("orders {}", orders.len()));
    Ok(EXIT_OK)
}

/// Prints the journal lines of one order, or all lines if the id is empty.
pub fn log(store: &Store, order_id: &str) -> Result<i32, AppError> {
    for line in store.read_journal()? {
        if order_id.is_empty() || journal_id(&line)? == order_id {
            say(&line);
        }
    }
    Ok(EXIT_OK)
}

fn journal_id(line: &str) -> Result<&str, AppError> {
    line.split(' ')
        .nth(1)
        .ok_or_else(|| refused(format!("journal line without an id: {}", line)))
}
