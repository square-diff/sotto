//! Orders: states, validation of input lines and state files, API body.

use serde_json::{json, Map, Value};

use crate::config::Config;
use crate::errors::{state_error, AppError};
use crate::sha256::sha256_hex;
use crate::util::valid_id;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Pending,
    Sent,
    Confirmed,
    Rejected,
    Failed,
    Cancelled,
}

pub const STATES: [State; 6] = [
    State::Pending,
    State::Sent,
    State::Confirmed,
    State::Rejected,
    State::Failed,
    State::Cancelled,
];
pub const FINAL_STATES: [State; 3] = [State::Confirmed, State::Rejected, State::Cancelled];
pub const CANCELLABLE_STATES: [State; 2] = [State::Pending, State::Failed];

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Sent => "sent",
            State::Confirmed => "confirmed",
            State::Rejected => "rejected",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }

    pub fn from_name(name: &str) -> Option<State> {
        STATES.iter().copied().find(|state| state.as_str() == name)
    }
}

const MAX_ITEMS: usize = 100;
const MAX_QTY: i64 = 1_000_000;
const MAX_UNIT: i64 = 1_000_000_000;

#[derive(Debug)]
pub struct Item {
    pub sku: String,
    pub qty: i64,
    pub unit: i64,
}

#[derive(Debug)]
pub struct Order {
    pub id: String,
    pub state: State,
    pub customer: String,
    pub currency: String,
    pub items: Vec<Item>,
    pub total: i64,
    pub attempts: u64,
    pub remote_id: String,
    pub reason: String,
}

fn items_total(items: &[Item]) -> i64 {
    // The item limits keep every product and the sum far inside 64 bits.
    items.iter().map(|item| item.qty * item.unit).sum()
}

fn parse_items(raw: &Value) -> Result<Vec<Item>, String> {
    let entries = raw
        .as_array()
        .filter(|entries| (1..=MAX_ITEMS).contains(&entries.len()))
        .ok_or_else(|| format!("items must be a list of 1 to {} entries", MAX_ITEMS))?;
    let mut items = Vec::new();
    for entry in entries {
        if !entry.is_object() {
            return Err("an item is not an object".to_string());
        }
        let sku = entry["sku"]
            .as_str()
            .filter(|sku| !sku.is_empty())
            .ok_or("an item has no sku")?;
        let qty = entry["qty"]
            .as_i64()
            .filter(|qty| (1..=MAX_QTY).contains(qty))
            .ok_or_else(|| format!("qty of {} is out of range", sku))?;
        let unit = entry["unit_cents"]
            .as_i64()
            .filter(|unit| (0..=MAX_UNIT).contains(unit))
            .ok_or_else(|| format!("unit_cents of {} is out of range", sku))?;
        items.push(Item {
            sku: sku.to_string(),
            qty,
            unit,
        });
    }
    Ok(items)
}

/// Validate one line of an import file; the error says what is wrong with it.
pub fn parse_line(text: &str, config: &Config) -> Result<Order, String> {
    let data: Value = serde_json::from_str(text).map_err(|_| "not valid JSON")?;
    if !data.is_object() {
        return Err("not a JSON object".to_string());
    }
    let id = data["id"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or("missing or malformed id")?;
    let customer = data["customer"]
        .as_str()
        .filter(|customer| !customer.is_empty())
        .ok_or("missing customer")?;
    let currency = data["currency"]
        .as_str()
        .filter(|currency| config.currencies.iter().any(|code| code == currency))
        .ok_or("currency is not configured")?;
    let items = parse_items(&data["items"])?;
    let total = items_total(&items);
    if total > config.max_order_cents {
        return Err("total is above max_order_cents".to_string());
    }
    Ok(Order {
        id: id.to_string(),
        state: State::Pending,
        customer: customer.to_string(),
        currency: currency.to_string(),
        items,
        total,
        attempts: 0,
        remote_id: String::new(),
        reason: String::new(),
    })
}

/// The JSON value stored in the order's state file.
pub fn to_state(order: &Order) -> Value {
    let items: Vec<Value> = order
        .items
        .iter()
        .map(|item| json!({"sku": item.sku, "qty": item.qty, "unit_cents": item.unit}))
        .collect();
    json!({
        "id": order.id,
        "state": order.state.as_str(),
        "customer": order.customer,
        "currency": order.currency,
        "items": items,
        "total_cents": order.total,
        "attempts": order.attempts,
        "remote_id": order.remote_id,
        "reason": order.reason,
    })
}

fn field<'a>(data: &'a Map<String, Value>, key: &str, name: &str) -> Result<&'a Value, AppError> {
    data.get(key)
        .ok_or_else(|| state_error(format!("{} has no {}", name, key)))
}

fn text_field(data: &Map<String, Value>, key: &str, name: &str) -> Result<String, AppError> {
    match field(data, key, name)? {
        Value::String(value) => Ok(value.clone()),
        _ => Err(state_error(format!("{} in {} is not a string", key, name))),
    }
}

/// Check the decoded content of a state file and build the order.
pub fn from_state(data: &Value, expected_id: &str, config: &Config) -> Result<Order, AppError> {
    let name = format!("{}.json", expected_id);
    let data = data
        .as_object()
        .ok_or_else(|| state_error(format!("{} is not a JSON object", name)))?;
    let id = text_field(data, "id", &name)?;
    if id != expected_id || !valid_id(&id) {
        return Err(state_error(format!("{} holds a different id", name)));
    }
    let state = State::from_name(&text_field(data, "state", &name)?)
        .ok_or_else(|| state_error(format!("{} has an unknown state", name)))?;
    let customer = text_field(data, "customer", &name)?;
    let currency = text_field(data, "currency", &name)?;
    if !config.currencies.contains(&currency) {
        return Err(state_error(format!(
            "{} has a currency that is not configured",
            name
        )));
    }
    let items = parse_items(field(data, "items", &name)?)
        .map_err(|error| state_error(format!("{}: {}", name, error)))?;
    let total = field(data, "total_cents", &name)?
        .as_i64()
        .filter(|total| *total == items_total(&items))
        .ok_or_else(|| {
            state_error(format!(
                "{} has a total that is not the sum of its items",
                name
            ))
        })?;
    let attempts = field(data, "attempts", &name)?
        .as_u64()
        .ok_or_else(|| state_error(format!("{} has a bad attempts count", name)))?;
    let remote_id = text_field(data, "remote_id", &name)?;
    let reason = text_field(data, "reason", &name)?;
    Ok(Order {
        id,
        state,
        customer,
        currency,
        items,
        total,
        attempts,
        remote_id,
        reason,
    })
}

pub fn api_body(order: &Order) -> Value {
    let items: Vec<Value> = order
        .items
        .iter()
        .map(|item| json!({"sku": item.sku, "qty": item.qty, "unit_cents": item.unit}))
        .collect();
    json!({
        "id": order.id,
        "customer": order.customer,
        "currency": order.currency,
        "total_cents": order.total,
        "items": items,
    })
}

pub fn idempotency_key(order: &Order) -> String {
    sha256_hex(format!("{}:{}", order.id, order.total).as_bytes())
}

/// The index of an order in `orders`.
pub fn find(orders: &[Order], order_id: &str) -> Option<usize> {
    orders.iter().position(|order| order.id == order_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::make_config;

    const LINE: &str = r#"{"id": "A-1", "customer": "acme", "currency": "EUR", "items": [{"sku": "X", "qty": 2, "unit_cents": 505}]}"#;

    #[test]
    fn parses_line() {
        let order = parse_line(LINE, &make_config(json!({})).unwrap()).unwrap();
        assert_eq!(order.total, 1010);
        assert_eq!(order.state, State::Pending);
    }

    #[test]
    fn rejects_bad_lines() {
        let limited = make_config(json!({"max_order_cents": 1000})).unwrap();
        assert!(parse_line(LINE, &limited).is_err());
        let config = make_config(json!({})).unwrap();
        assert!(parse_line("{", &config).is_err());
        assert!(parse_line(&LINE.replace("EUR", "USD"), &config).is_err());
        assert!(parse_line(&LINE.replace("2,", "0,"), &config).is_err());
    }

    #[test]
    fn state_round_trip() {
        let config = make_config(json!({})).unwrap();
        let order = parse_line(LINE, &config).unwrap();
        let again = from_state(&to_state(&order), "A-1", &config).unwrap();
        assert_eq!(again.total, order.total);
        assert_eq!(again.items[0].sku, "X");
    }

    #[test]
    fn state_total_must_match() {
        let config = make_config(json!({})).unwrap();
        let mut data = to_state(&parse_line(LINE, &config).unwrap());
        data["total_cents"] = json!(1);
        assert!(from_state(&data, "A-1", &config).is_err());
    }

    #[test]
    fn makes_idempotency_key() {
        let order = parse_line(LINE, &make_config(json!({})).unwrap()).unwrap();
        assert_eq!(idempotency_key(&order), sha256_hex(b"A-1:1010"));
    }
}
