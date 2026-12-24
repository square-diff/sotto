//! Loading and validating the configuration file.

use std::fs;

use serde_json::{Map, Value};

use crate::errors::{config_error, AppError};

pub const DEFAULT_PATH: &str = "ordq.json";
const MAX_ORDER_LIMIT: u64 = 100_000_000_000_000_000;

const KNOWN_KEYS: [&str; 7] = [
    "api_url",
    "state_dir",
    "max_attempts",
    "retry_wait_ms",
    "timeout_ms",
    "max_order_cents",
    "currencies",
];

#[derive(Debug)]
pub struct Config {
    pub api_url: String,
    pub state_dir: String,
    pub max_attempts: u64,
    pub retry_wait_ms: u64,
    pub timeout_ms: u64,
    pub max_order_cents: i64,
    pub currencies: Vec<String>,
}

fn text(data: &Map<String, Value>, key: &str, default: &str) -> Result<String, AppError> {
    match data.get(key) {
        None => Ok(default.to_string()),
        Some(Value::String(value)) if !value.is_empty() => Ok(value.clone()),
        Some(_) => Err(config_error(format!("{} must be a non-empty string", key))),
    }
}

fn number(
    data: &Map<String, Value>,
    key: &str,
    default: u64,
    low: u64,
    high: u64,
) -> Result<u64, AppError> {
    match data.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .filter(|number| (low..=high).contains(number))
            .ok_or_else(|| config_error(format!("{} must be from {} to {}", key, low, high))),
    }
}

fn valid_currency_code(code: &str) -> bool {
    code.len() == 3 && code.chars().all(|c| c.is_ascii_uppercase())
}

fn currencies(data: &Map<String, Value>, default: &[&str]) -> Result<Vec<String>, AppError> {
    let codes = match data.get("currencies") {
        None => return Ok(default.iter().map(|code| code.to_string()).collect()),
        Some(Value::Array(codes)) if !codes.is_empty() => codes,
        Some(_) => return Err(config_error("currencies must be a non-empty list")),
    };
    let mut result: Vec<String> = Vec::new();
    for code in codes {
        let code = code
            .as_str()
            .filter(|code| valid_currency_code(code))
            .ok_or_else(|| config_error("currency codes are three capital letters"))?;
        if result.iter().any(|known| known == code) {
            return Err(config_error(format!("currency {} is listed twice", code)));
        }
        result.push(code.to_string());
    }
    Ok(result)
}

/// Build a `Config` from the decoded JSON value of the config file.
pub fn parse(data: &Value) -> Result<Config, AppError> {
    let data = data
        .as_object()
        .ok_or_else(|| config_error("the file must contain a JSON object"))?;
    for key in data.keys() {
        if !KNOWN_KEYS.contains(&key.as_str()) {
            return Err(config_error(format!("unknown key {}", key)));
        }
    }
    let api_url = text(data, "api_url", "")?;
    if api_url.is_empty() {
        return Err(config_error("api_url is required"));
    }
    Ok(Config {
        api_url,
        state_dir: text(data, "state_dir", "state")?,
        max_attempts: number(data, "max_attempts", 3, 1, 10)?,
        retry_wait_ms: number(data, "retry_wait_ms", 500, 0, 60_000)?,
        timeout_ms: number(data, "timeout_ms", 5_000, 100, 60_000)?,
        max_order_cents: number(data, "max_order_cents", 100_000_000, 1, MAX_ORDER_LIMIT)? as i64,
        currencies: currencies(data, &["EUR"])?,
    })
}

pub fn load(path: &str) -> Result<Config, AppError> {
    let bytes = fs::read(path).map_err(|_| config_error(format!("cannot read {}", path)))?;
    let text = String::from_utf8(bytes)?;
    let data = serde_json::from_str(&text)
        .map_err(|_| config_error(format!("{} is not valid JSON", path)))?;
    parse(&data)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// Parses a minimal configuration with the keys of `extra` added.
    pub fn make_config(extra: Value) -> Result<Config, AppError> {
        let mut data = json!({"api_url": "http://127.0.0.1:1"});
        for (key, value) in extra.as_object().unwrap() {
            data[key] = value.clone();
        }
        parse(&data)
    }

    #[test]
    fn has_defaults() {
        let loaded = make_config(json!({})).unwrap();
        assert_eq!(loaded.max_attempts, 3);
        assert_eq!(loaded.currencies, ["EUR"]);
    }

    #[test]
    fn rejects_unknown_key() {
        assert!(make_config(json!({"colour": "red"})).is_err());
    }

    #[test]
    fn rejects_out_of_range() {
        assert!(make_config(json!({"max_attempts": 0})).is_err());
        assert!(make_config(json!({"currencies": ["eur"]})).is_err());
    }
}
